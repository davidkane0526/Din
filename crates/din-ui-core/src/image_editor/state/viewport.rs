//! 视口缩放与坐标换算。

use din_core::{PhysicalPoint, PhysicalRect};

pub const MIN_ZOOM: f32 = 0.10;

pub const MAX_ZOOM: f32 = 5.0;

/// 视口缩放与居中平移变换。
#[derive(Debug, Clone, Copy)]
pub struct ViewportTransform {
    pub zoom: f32,
    /// 图像中心相对画布视口中心的屏幕像素偏移。
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

impl ViewportTransform {
    /// 自动缩放使整张图片舒适居中贴合视口（不主动放大超过 100%）。
    pub fn fit_to_canvas(&mut self, img_w: u32, img_h: u32, canvas_rect: PhysicalRect, scale: f32) {
        let pad = 28.0 * scale.clamp(1.0, 3.0);
        let avail_w = (canvas_rect.width as f32 - pad * 2.0).max(40.0);
        let avail_h = (canvas_rect.height as f32 - pad * 2.0).max(40.0);
        let zx = avail_w / img_w.max(1) as f32;
        let zy = avail_h / img_h.max(1) as f32;
        self.zoom = zx.min(zy).min(1.0).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// 重置为 100% 原始像素视图并居中。
    pub fn reset_actual_size(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn zoom_percent(&self) -> u32 {
        (self.zoom * 100.0).round().max(1.0) as u32
    }

    /// 返回图像在窗口客户区中的浮点矩形 `(x, y, width, height)`。
    pub fn image_screen_rect(
        &self,
        canvas_rect: PhysicalRect,
        img_w: u32,
        img_h: u32,
    ) -> (f32, f32, f32, f32) {
        let cx = canvas_rect.x as f32 + canvas_rect.width as f32 * 0.5 + self.pan_x;
        let cy = canvas_rect.y as f32 + canvas_rect.height as f32 * 0.5 + self.pan_y;
        let sw = img_w as f32 * self.zoom;
        let sh = img_h as f32 * self.zoom;
        (cx - sw * 0.5, cy - sh * 0.5, sw, sh)
    }

    /// 以鼠标所在客户区点为锚点平滑缩放：
    /// - 指针位于图像内部时保持指针下像素静止；
    /// - 指针位于四周空白点阵区时围绕图像当前中心缩放，避免画面莫名漂移。
    pub fn zoom_around_point(
        &mut self,
        factor: f32,
        anchor: PhysicalPoint,
        canvas_rect: PhysicalRect,
        img_w: u32,
        img_h: u32,
    ) -> bool {
        let next_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (next_zoom - self.zoom).abs() < 1e-4 {
            return false;
        }
        let (sx, sy, sw, sh) = self.image_screen_rect(canvas_rect, img_w, img_h);
        let ax = anchor.x as f32;
        let ay = anchor.y as f32;
        let inside_img = ax >= sx && ax <= sx + sw && ay >= sy && ay <= sy + sh;
        if inside_img {
            let ix = (ax - sx) / self.zoom;
            let iy = (ay - sy) / self.zoom;
            let canvas_cx = canvas_rect.x as f32 + canvas_rect.width as f32 * 0.5;
            let canvas_cy = canvas_rect.y as f32 + canvas_rect.height as f32 * 0.5;
            let new_img_x = ax - ix * next_zoom;
            let new_img_y = ay - iy * next_zoom;
            let new_center_x = new_img_x + img_w as f32 * next_zoom * 0.5;
            let new_center_y = new_img_y + img_h as f32 * next_zoom * 0.5;
            self.pan_x = new_center_x - canvas_cx;
            self.pan_y = new_center_y - canvas_cy;
        }
        self.zoom = next_zoom;
        self.clamp_pan(canvas_rect, img_w, img_h);
        true
    }

    /// 限制平移范围，确保图像始终至少保留一部分在画布视口内可见，不会拖丢到屏外。
    pub fn clamp_pan(&mut self, canvas_rect: PhysicalRect, img_w: u32, img_h: u32) {
        let sw = img_w as f32 * self.zoom;
        let sh = img_h as f32 * self.zoom;
        let cw = canvas_rect.width as f32;
        let ch = canvas_rect.height as f32;
        let keep_x = (sw * 0.5).min(64.0);
        let keep_y = (sh * 0.5).min(64.0);
        let max_pan_x = (cw * 0.5 + sw * 0.5 - keep_x).max(0.0);
        let max_pan_y = (ch * 0.5 + sh * 0.5 - keep_y).max(0.0);
        self.pan_x = self.pan_x.clamp(-max_pan_x, max_pan_x);
        self.pan_y = self.pan_y.clamp(-max_pan_y, max_pan_y);
    }

    pub fn client_to_image_f32(
        &self,
        pt: PhysicalPoint,
        canvas_rect: PhysicalRect,
        img_w: u32,
        img_h: u32,
    ) -> (f32, f32) {
        let (sx, sy, _, _) = self.image_screen_rect(canvas_rect, img_w, img_h);
        (
            (pt.x as f32 - sx) / self.zoom,
            (pt.y as f32 - sy) / self.zoom,
        )
    }

    pub fn client_to_image_clamped(
        &self,
        pt: PhysicalPoint,
        canvas_rect: PhysicalRect,
        img_w: u32,
        img_h: u32,
    ) -> PhysicalPoint {
        let (fx, fy) = self.client_to_image_f32(pt, canvas_rect, img_w, img_h);
        PhysicalPoint::new(
            (fx.round() as i32).clamp(0, img_w as i32),
            (fy.round() as i32).clamp(0, img_h as i32),
        )
    }

    pub fn image_to_client(
        &self,
        ix: f32,
        iy: f32,
        canvas_rect: PhysicalRect,
        img_w: u32,
        img_h: u32,
    ) -> (f32, f32) {
        let (sx, sy, _, _) = self.image_screen_rect(canvas_rect, img_w, img_h);
        (sx + ix * self.zoom, sy + iy * self.zoom)
    }
}
