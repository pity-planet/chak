use objc2_core_graphics::*;
use ol_core::window::Rect;

pub struct Display {
    pub frame: Rect,
    pub scale: f64,
    pub pixels: (i32, i32),
    pub dpi: i32,
    pub mm: Option<(i32, i32)>,
}
impl Display {
    pub fn origin(&self) -> (i32, i32) {
        (self.frame.x as i32, self.frame.y as i32)
    }
}
pub fn list() -> Option<Vec<Display>> {
    let mut ids = [0; 32];
    let mut count = 0;
    // SAFETY: output capacity is the length supplied.
    if unsafe { CGGetActiveDisplayList(32, ids.as_mut_ptr(), &mut count) } != CGError::Success {
        return None;
    }
    Some(
        ids[..count as usize]
            .iter()
            .filter_map(|&id| {
                let b = CGDisplayBounds(id);
                let frame = Rect::new(b.origin.x, b.origin.y, b.size.width, b.size.height);
                if frame.w < 1. || frame.h < 1. {
                    return None;
                }
                let size = CGDisplayScreenSize(id);
                let mut mm = ((size.width * 10.).round() as i32, (size.height * 10.).round() as i32);
                let mut pixels = CGDisplayCopyDisplayMode(id)
                    .map(|m| {
                        (CGDisplayMode::pixel_width(Some(&m)) as i32, CGDisplayMode::pixel_height(Some(&m)) as i32)
                    })
                    .unwrap_or((frame.w as i32, frame.h as i32));
                if (pixels.0 > pixels.1) != (frame.w > frame.h) {
                    pixels = (pixels.1, pixels.0);
                }
                if (mm.0 > mm.1) != (frame.w > frame.h) {
                    mm = (mm.1, mm.0);
                }
                let mm = (mm.0 > 0 && mm.1 > 0).then_some(mm);
                let scale = f64::from(pixels.0) / frame.w;
                let dpi = mm.map_or(96. * scale, |(w, _)| f64::from(pixels.0) * 254. / f64::from(w)).round() as i32;
                Some(Display { frame, scale, pixels, dpi, mm })
            })
            .collect(),
    )
}
pub fn identify() {
    let frames = list().unwrap_or_default().into_iter().map(|d| d.frame).collect();
    let _ = crate::on_main(move |m| crate::hud::identify(m, frames));
}
