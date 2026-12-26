use ol_core::{AppError, AppResult};

pub fn check(w: u32, h: u32) -> AppResult<()> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 100_000_000 {
        return Err(AppError::invalid("이미지가 너무 큽니다. 1억 화소까지 사용할 수 있습니다."));
    }
    Ok(())
}

pub fn fit(w: f64, h: f64, side: u32) -> AppResult<(u32, u32)> {
    if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) || side == 0 {
        return Err(AppError::invalid("PDF의 쪽을 읽지 못했습니다."));
    }
    let scale = side as f64 / w.max(h);
    let dim = |v: f64| ((v * scale).round() as u32).max(1);
    let size = (dim(w), dim(h));
    check(size.0, size.1)?;
    Ok(size)
}

pub fn video(w: u32, h: u32, small: bool) -> AppResult<(u32, u32)> {
    check(w, h)?;
    let width = if small { w.min(1280) } else { w };
    let even = |n: u32| (n & !1).max(2);
    Ok((even(width), even((h as f64 * width as f64 / w as f64).round() as u32)))
}

pub fn trim(start: f64, end: f64, length: f64) -> AppResult<(i64, i64)> {
    let ticks = |s: f64| (s * 1e7).round() as i64;
    if !(0. <= start && start < end && end <= length && length.is_finite()) || ticks(start) >= ticks(end) {
        return Err(AppError::invalid("시작 시간과 끝 시간을 확인하세요."));
    }
    Ok((ticks(start), ticks(end)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trim_uses_absolute_end_ticks() {
        assert_eq!(trim(1.25, 3., 3.), Ok((12_500_000, 30_000_000)));
        assert!(trim(0., 4., 3.).is_err());
        assert!(trim(f64::NAN, 1., 3.).is_err());
        assert!(trim(1., 1.000000001, 3.).is_err());
    }
    #[test]
    fn bounds() {
        assert!(check(10000, 10000).is_ok());
        assert!(check(u32::MAX, u32::MAX).is_err());
        assert!(fit(1., 1., 10001).is_err());
        assert!(fit(f64::NAN, 1., 10).is_err());
        assert_eq!(fit(3., 4., 100), Ok((75, 100)));
    }
    #[test]
    fn downscale() {
        assert_eq!(video(3840, 2160, true), Ok((1280, 720)));
        assert_eq!(video(640, 480, true), Ok((640, 480)));
        assert_eq!(video(1920, 1080, false), Ok((1920, 1080)));
    }
}
