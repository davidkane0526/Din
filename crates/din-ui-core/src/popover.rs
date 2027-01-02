//! 带指向箭头的悬浮选项菜单：定位、命中与绘制。

use din_core::{PhysicalPoint, PhysicalRect, Tr};

use crate::appearance::active_palette;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, ACCENT, WHITE};
use crate::widgets::fit_width;

/// 带指向箭头的悬浮下拉菜单数据描述。
pub struct PopoverMenuSpec<'a> {
    pub title: &'a str,
    pub items: &'a [Tr],
    pub selected: usize,
    pub hovered: Option<usize>,
}

/// 带指向箭头的悬浮菜单定位与内部命中布局（坐标均为弹窗窗口局部坐标）。
#[derive(Debug, Clone)]
pub struct PopoverPlacement {
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub card_rect: PhysicalRect,
    pub title_rect: PhysicalRect,
    pub item_rects: Vec<PhysicalRect>,
    pub arrow_cx: f32,
    pub arrow_down: bool,
}

impl PopoverPlacement {
    pub fn hit_item(&self, pt: PhysicalPoint) -> Option<usize> {
        self.item_rects.iter().position(|r| r.contains(pt))
    }
}

/// 菜单卡片宽度（像素）：`base` 为设计稿宽度（DIP），英文放不下时加宽。
pub fn popover_card_width(base: f32, title: &str, items: &[Tr], scale: f32) -> i32 {
    let base = (base * scale).round() as i32;
    let mut labels: Vec<&str> = items.iter().map(|t| t.text()).collect();
    labels.push(title);
    fit_width(base, &labels, TextStyle::UiSemibold, 56.0, scale)
}

pub fn compute_popover_placement_in_bounds(
    bar_rc: PhysicalRect,
    anchor_btn: PhysicalRect,
    card_w: i32,
    item_count: usize,
    scale: f32,
    work: PhysicalRect,
) -> PopoverPlacement {
    let t = ToolbarTheme::for_scale(scale);
    let pad = t.popover_pad;
    let title_gap = (2.0 * t.scale).round() as i32;
    let rows_h = if item_count == 0 {
        0
    } else {
        item_count as i32 * t.popover_row_h + (item_count as i32 - 1) * t.popover_row_gap
    };
    let card_h = pad * 2 + t.popover_title_h + title_gap + rows_h;
    let arrow_h_i = t.popover_arrow_h.ceil() as i32;
    let shadow_pad = t.popover_shadow_pad;

    let win_w = card_w + shadow_pad * 2;
    let win_h = card_h + arrow_h_i + shadow_pad * 2;

    let anchor_cx_screen = bar_rc.x + anchor_btn.x + anchor_btn.width as i32 / 2;
    let min_x = work.x + 8;
    let card_screen_x =
        (anchor_cx_screen - card_w / 2).clamp(min_x, (work.right() - card_w - 8).max(min_x));
    let win_x = card_screen_x - shadow_pad;

    let gap = t.popover_gap;
    let arrow_down = bar_rc.y - gap - arrow_h_i - card_h >= work.y + 8;
    let (win_y, card_y) = if arrow_down {
        let card_screen_y = bar_rc.y - gap - arrow_h_i - card_h;
        (card_screen_y - shadow_pad, shadow_pad)
    } else {
        let card_screen_y =
            (bar_rc.bottom() + gap + arrow_h_i).min((work.bottom() - card_h - 8).max(work.y + 8));
        (
            card_screen_y - arrow_h_i - shadow_pad,
            shadow_pad + arrow_h_i,
        )
    };

    let card_rect = PhysicalRect::new(shadow_pad, card_y, card_w as u32, card_h as u32);
    let inner_w = (card_w - pad * 2).max(1) as u32;
    let title_rect = PhysicalRect::new(
        card_rect.x + pad,
        card_rect.y + pad,
        inner_w,
        t.popover_title_h as u32,
    );

    let mut y = card_rect.y + pad + t.popover_title_h + title_gap;
    let mut item_rects = Vec::with_capacity(item_count);
    for _ in 0..item_count {
        item_rects.push(PhysicalRect::new(
            card_rect.x + pad,
            y,
            inner_w,
            t.popover_row_h as u32,
        ));
        y += t.popover_row_h + t.popover_row_gap;
    }

    let min_arrow_x = card_rect.x as f32 + t.popover_radius + t.popover_arrow_half_w + 2.0;
    let max_arrow_x = (card_rect.right() as f32 - t.popover_radius - t.popover_arrow_half_w - 2.0)
        .max(min_arrow_x);
    let arrow_cx = ((anchor_cx_screen - win_x) as f32).clamp(min_arrow_x, max_arrow_x);

    PopoverPlacement {
        win_x,
        win_y,
        win_w,
        win_h,
        card_rect,
        title_rect,
        item_rects,
        arrow_cx,
        arrow_down,
    }
}

/// 圆角矩形 + 圆润指向箭头气泡的一体化有符号距离场（负值在气泡内，0 为轮廓边界）。
fn sd_popover_bubble(px: f32, py: f32, placement: &PopoverPlacement, t: ToolbarTheme) -> f32 {
    let card = placement.card_rect;
    let radius = t.popover_radius;
    let cx = card.x as f32 + card.width as f32 * 0.5;
    let cy = card.y as f32 + card.height as f32 * 0.5;
    let hx = card.width as f32 * 0.5 - radius;
    let hy = card.height as f32 * 0.5 - radius;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let d_box = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;

    let tip_r = 1.15 * t.scale;
    let overlap = 2.0 * t.scale;
    let inner_h = (t.popover_arrow_h - tip_r).max(1.0) + overlap;
    let slope = t.popover_arrow_half_w / t.popover_arrow_h.max(1.0);
    let inner_w = inner_h * slope;

    let u = (px - placement.arrow_cx).abs();
    let v = if placement.arrow_down {
        py - (card.bottom() as f32 - overlap)
    } else {
        (card.y as f32 + overlap) - py
    };

    // 对称等腰三角形 (0,0)-(inner_w,0)-(0,inner_h) 的精确距离场
    let len_sq = inner_w * inner_w + inner_h * inner_h;
    let proj = (((u - inner_w) * (-inner_w) + v * inner_h) / len_sq).clamp(0.0, 1.0);
    let qx = inner_w * (1.0 - proj);
    let qy = inner_h * proj;
    let dist_hyp = (u - qx).hypot(v - qy);
    let dist_base = (u - inner_w).max(0.0).hypot(v);
    let inside = v >= 0.0 && (u - inner_w) * inner_h + v * inner_w <= 0.0;
    let d_tri = if inside {
        -dist_hyp.min(dist_base)
    } else {
        dist_hyp.min(dist_base)
    } - tip_r;

    d_box.min(d_tri)
}

/// 绘制弹窗，返回预乘 BGRA 像素、单独的不透明度平面（系统文字绘制会破坏像素里的 Alpha）和待绘文字。
pub fn rasterize_popover_menu(
    placement: &PopoverPlacement,
    spec: &PopoverMenuSpec<'_>,
    scale: f32,
) -> (Vec<u8>, Vec<u8>, Vec<TextRun>) {
    let palette = active_palette(false);
    let t = ToolbarTheme::for_scale(scale);
    let w = placement.win_w as usize;
    let h = placement.win_h as usize;
    let mut bgra = vec![0u8; w * h * 4];
    let mut alpha_plane = vec![0u8; w * h];

    let shadow_dy = 2.5 * t.scale;
    let shadow_radius = 9.5 * t.scale;
    let shadow_peak = if palette.is_dark { 0.34_f32 } else { 0.16_f32 };
    let br = palette.border.r as f32;
    let bg = palette.border.g as f32;
    let bb = palette.border.b as f32;
    let card_r = palette.dropdown_bg.r as f32;
    let card_g = palette.dropdown_bg.g as f32;
    let card_b = palette.dropdown_bg.b as f32;

    for py in 0..h {
        let fy = py as f32 + 0.5;
        for px in 0..w {
            let fx = px as f32 + 0.5;
            let d = sd_popover_bubble(fx, fy, placement, t);
            let d_sh = sd_popover_bubble(fx, fy - shadow_dy, placement, t);

            // 预乘 Alpha 合成：底层柔和阴影 -> 气泡细边框 -> 卡片内部底色
            let mut a = if d_sh < shadow_radius {
                let norm = (d_sh.max(0.0) / shadow_radius).clamp(0.0, 1.0);
                (1.0 - norm).powf(2.4) * shadow_peak
            } else {
                0.0
            };
            let mut r = 0.0_f32;
            let mut g = 0.0_f32;
            let mut b = 0.0_f32;

            let cov_outer = (0.5 - d).clamp(0.0, 1.0);
            if cov_outer > 0.0 {
                let inv = 1.0 - cov_outer;
                r = br * cov_outer + r * inv;
                g = bg * cov_outer + g * inv;
                b = bb * cov_outer + b * inv;
                a = cov_outer + a * inv;
            }

            let cov_inner = (0.5 - (d + t.border_width)).clamp(0.0, 1.0);
            if cov_inner > 0.0 {
                let inv = 1.0 - cov_inner;
                r = card_r * cov_inner + r * inv;
                g = card_g * cov_inner + g * inv;
                b = card_b * cov_inner + b * inv;
                a = cov_inner + a * inv;
            }

            let idx = py * w + px;
            let out_a = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            alpha_plane[idx] = out_a;
            if out_a > 0 {
                let off = idx * 4;
                bgra[off] = b.round().clamp(0.0, 255.0) as u8;
                bgra[off + 1] = g.round().clamp(0.0, 255.0) as u8;
                bgra[off + 2] = r.round().clamp(0.0, 255.0) as u8;
                bgra[off + 3] = out_a;
            }
        }
    }

    let mut texts = Vec::with_capacity(spec.items.len() + 1);
    {
        let mut surface = Surface::new(w, h, &mut bgra);
        let tr = placement.title_rect;
        texts.push(TextRun {
            x: tr.x,
            y: tr.y,
            width: tr.width as i32,
            height: tr.height as i32,
            text: spec.title.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: palette.text_hint,
        });

        for (i, (&label, &r)) in spec.items.iter().zip(&placement.item_rects).enumerate() {
            let selected = spec.selected == i;
            let hovered = spec.hovered == Some(i);
            if selected {
                surface.fill_rounded_rect(r, t.btn_radius, ACCENT);
            } else if hovered {
                surface.fill_rounded_rect(r, t.btn_radius, palette.hover);
            }
            texts.push(TextRun {
                x: r.x,
                y: r.y,
                width: r.width as i32,
                height: r.height as i32,
                text: label.text().into(),
                style: TextStyle::UiSemibold,
                align: TextAlign::Center,
                color: if selected {
                    WHITE
                } else {
                    palette.text_primary
                },
            });
        }
    }
    (bgra, alpha_plane, texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popover_flips_arrow_and_hits_items() {
        let btn = PhysicalRect::new(30, 6, 62, 38);
        let bar_low = PhysicalRect::new(500, 600, 300, 50);
        let above = compute_popover_placement_in_bounds(
            bar_low,
            btn,
            108,
            4,
            1.0,
            PhysicalRect::new(0, 0, 1920, 1080),
        );
        assert!(above.arrow_down);
        assert_eq!(above.item_rects.len(), 4);
        let second = above.item_rects[1];
        assert_eq!(
            above.hit_item(PhysicalPoint::new(second.x + 10, second.y + 10)),
            Some(1)
        );

        let bar_top = PhysicalRect::new(500, 20, 300, 50);
        let below = compute_popover_placement_in_bounds(
            bar_top,
            btn,
            108,
            4,
            1.0,
            PhysicalRect::new(0, 0, 1920, 1080),
        );
        assert!(!below.arrow_down);
        assert!(below.card_rect.y > above.card_rect.y);
    }

    #[test]
    fn bubble_sdf_includes_arrow_tip_and_card_center() {
        let t = ToolbarTheme::for_scale(1.0);
        let btn = PhysicalRect::new(30, 6, 62, 38);
        let bar_low = PhysicalRect::new(500, 600, 300, 50);
        let placement = compute_popover_placement_in_bounds(
            bar_low,
            btn,
            108,
            4,
            1.0,
            PhysicalRect::new(0, 0, 1920, 1080),
        );
        let card = placement.card_rect;
        let d_center = sd_popover_bubble(
            card.x as f32 + card.width as f32 * 0.5,
            card.y as f32 + card.height as f32 * 0.5,
            &placement,
            t,
        );
        assert!(d_center < -10.0);

        let d_near_tip = sd_popover_bubble(
            placement.arrow_cx,
            card.bottom() as f32 + t.popover_arrow_h - 1.5,
            &placement,
            t,
        );
        assert!(d_near_tip < 0.0);

        let d_outside_tip = sd_popover_bubble(
            placement.arrow_cx,
            card.bottom() as f32 + t.popover_arrow_h + 3.0,
            &placement,
            t,
        );
        assert!(d_outside_tip > 2.0);
    }

    #[test]
    fn popover_stays_on_a_negative_coordinate_screen() {
        // 工具栏在左侧副屏（负坐标）上，弹层不能被钳回主屏。
        let work = PhysicalRect::new(-1920, 0, 1920, 1040);
        let btn = PhysicalRect::new(30, 6, 62, 38);
        let bar = PhysicalRect::new(-1500, 600, 300, 50);
        let p = compute_popover_placement_in_bounds(bar, btn, 108, 4, 1.0, work);
        assert!(p.arrow_down);
        assert!(p.win_x >= work.x && p.win_x + p.win_w <= work.right());
        assert!(p.win_y >= work.y - 20 && p.win_y < bar.y);
    }
}
