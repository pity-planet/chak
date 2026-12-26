//! Small safe wrapper over the Accessibility client API.

use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGSize};
use ol_core::window::Rect;
use ol_core::{AppError, AppResult, ErrorCode};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;

thread_local! {
    /// A hung app must not hang us.
    static TIMEOUT_SECONDS: Cell<f32> = const { Cell::new(0.4) };
}
/// For threads that may wait even less, such as the key handler.
pub fn set_thread_timeout(seconds: f32) {
    TIMEOUT_SECONDS.with(|t| t.set(seconds));
}

#[derive(Clone, PartialEq)]
pub struct Element(CFRetained<AXUIElement>);

// SAFETY: AXUIElement is an immutable, thread-safe Core Foundation reference; every use is a synchronous message
// to another process and carries no thread affinity.
unsafe impl Send for Element {}

pub fn error(e: AXError) -> AppError {
    match e {
        AXError::APIDisabled => {
            AppError::new(ErrorCode::PermissionDenied, "손쉬운 사용 권한이 필요합니다. 시스템 설정에서 허용하세요.")
        }
        AXError::InvalidUIElement => AppError::new(ErrorCode::NotFound, "창이 이미 닫혔습니다."),
        AXError::CannotComplete => AppError::new(ErrorCode::Timeout, "앱이 응답하지 않습니다."),
        AXError::ActionUnsupported | AXError::AttributeUnsupported | AXError::NotImplemented => {
            AppError::unsupported("이 앱의 창에서는 사용할 수 없는 기능입니다.")
        }
        other => AppError::internal(format!("창을 조절하지 못했습니다 ({}).", other.0)),
    }
}

fn check(e: AXError) -> AppResult<()> {
    if e == AXError::Success {
        Ok(())
    } else {
        Err(error(e))
    }
}

impl Element {
    pub fn app(pid: i32) -> Self {
        // SAFETY: any pid is accepted; a dead one only makes later calls fail.
        let e = unsafe { AXUIElement::new_application(pid) };
        // SAFETY: plain setter on a valid element.
        unsafe { e.set_messaging_timeout(TIMEOUT_SECONDS.with(Cell::get)) };
        Self(e)
    }

    fn get(&self, name: &str) -> AppResult<CFRetained<CFType>> {
        let mut out: *const CFType = std::ptr::null();
        // SAFETY: `out` is a valid out-pointer; on success it receives a reference we own.
        check(unsafe { self.0.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut out)) })?;
        NonNull::new(out.cast_mut())
            // SAFETY: a Copy-rule result, retained for us exactly once.
            .map(|p| unsafe { CFRetained::from_raw(p) })
            .ok_or_else(|| AppError::internal("창 정보를 읽지 못했습니다."))
    }

    pub fn string(&self, name: &str) -> Option<String> {
        self.get(name).ok()?.downcast_ref::<CFString>().map(ToString::to_string)
    }
    pub fn url(&self, name: &str) -> Option<String> {
        self.get(name).ok()?.downcast_ref::<objc2_core_foundation::CFURL>().map(|u| u.string().to_string())
    }
    pub fn number(&self, name: &str) -> Option<i64> {
        self.get(name).ok()?.downcast_ref::<objc2_core_foundation::CFNumber>()?.as_i64()
    }
    pub fn flag(&self, name: &str) -> AppResult<bool> {
        Ok(self.get(name)?.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
    }
    pub fn element(&self, name: &str) -> AppResult<Element> {
        let v = self.get(name)?;
        v.downcast::<AXUIElement>()
            .map(Self::with_timeout)
            .map_err(|_| AppError::internal("창 정보를 읽지 못했습니다."))
    }
    /// The smallest part of this element at a point. Works for windows on another desktop too, where asking the app
    /// what lies at a point finds nothing.
    pub fn part_at(&self, x: f64, y: f64) -> Element {
        let mut here = self.clone();
        for _ in 0..40 {
            let next = here
                .elements("AXChildren")
                .unwrap_or_default()
                .into_iter()
                .rev()
                .find(|c| c.bounds().is_ok_and(|r| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h));
            let Some(next) = next else { break };
            here = next;
        }
        here
    }
    pub fn elements(&self, name: &str) -> AppResult<Vec<Element>> {
        let v = self.get(name)?;
        let array = v.downcast::<CFArray>().map_err(|_| AppError::internal("창 목록을 읽지 못했습니다."))?;
        // SAFETY: Accessibility arrays hold CF objects; each is checked again by the downcast below.
        let array: CFRetained<CFArray<CFType>> = unsafe { CFRetained::cast_unchecked(array) };
        Ok(array.iter().filter_map(|e| e.downcast::<AXUIElement>().ok()).map(Self::with_timeout).collect())
    }
    fn with_timeout(e: CFRetained<AXUIElement>) -> Self {
        // SAFETY: plain setter on a valid element.
        unsafe { e.set_messaging_timeout(TIMEOUT_SECONDS.with(Cell::get)) };
        Self(e)
    }

    pub fn settable(&self, name: &str) -> bool {
        let mut out = 0u8;
        // SAFETY: `out` is a valid out-pointer for one Boolean.
        let e = unsafe { self.0.is_attribute_settable(&CFString::from_str(name), NonNull::from(&mut out)) };
        e == AXError::Success && out != 0
    }
    pub fn set_flag(&self, name: &str, value: bool) -> AppResult<()> {
        // SAFETY: a CFBoolean is what every attribute used with this method takes.
        check(unsafe { self.0.set_attribute_value(&CFString::from_str(name), CFBoolean::new(value)) })
    }
    pub fn press(&self, action: &str) -> AppResult<()> {
        // SAFETY: valid element and action name.
        check(unsafe { self.0.perform_action(&CFString::from_str(action)) })
    }

    fn geometry<T: Default>(&self, name: &str, kind: AXValueType) -> AppResult<T> {
        let v = self.get(name)?;
        let v = v.downcast_ref::<AXValue>().ok_or_else(|| AppError::internal("창 위치를 읽지 못했습니다."))?;
        let mut out = T::default();
        // SAFETY: callers pair CGPoint/CGSize with the matching AXValueType; the call fails on any other content.
        if unsafe { v.value(kind, NonNull::from(&mut out).cast::<c_void>()) } {
            Ok(out)
        } else {
            Err(AppError::internal("창 위치를 읽지 못했습니다."))
        }
    }
    fn set_geometry<T>(&self, name: &str, kind: AXValueType, mut value: T) -> AppResult<()> {
        // SAFETY: as in `geometry`; the value is copied into the new AXValue.
        let v = unsafe { AXValue::new(kind, NonNull::from(&mut value).cast::<c_void>()) }
            .ok_or_else(|| AppError::internal("창 위치를 바꾸지 못했습니다."))?;
        // SAFETY: position and size attributes take exactly this AXValue kind.
        check(unsafe { self.0.set_attribute_value(&CFString::from_str(name), &v) })
    }

    pub fn bounds(&self) -> AppResult<Rect> {
        let p: CGPoint = self.geometry("AXPosition", AXValueType::CGPoint)?;
        let s: CGSize = self.geometry("AXSize", AXValueType::CGSize)?;
        Ok(Rect::new(p.x, p.y, s.width, s.height))
    }
    pub fn set_position(&self, r: &Rect) -> AppResult<()> {
        self.set_geometry("AXPosition", AXValueType::CGPoint, CGPoint { x: r.x, y: r.y })
    }
    pub fn set_size(&self, r: &Rect) -> AppResult<()> {
        self.set_geometry("AXSize", AXValueType::CGSize, CGSize { width: r.w, height: r.h })
    }
}
