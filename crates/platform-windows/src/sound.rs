use ol_core::{platform::Audio, AppError, AppResult};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::{StructuredStorage::PropVariantToStringAlloc, *},
};
pub fn access(level: Option<f64>, mute: Option<bool>) -> AppResult<Audio> {
    crate::apps::shell(move |_| endpoint(level, mute).map_err(|_| AppError::internal("음량을 조절하지 못했습니다.")))
}
fn endpoint(level: Option<f64>, mute: Option<bool>) -> windows::core::Result<Audio> {
    // SAFETY: all endpoint interfaces stay in the initialized apartment, with no event context.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let name = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
            .ok()
            .and_then(|v| crate::apps::string(PropVariantToStringAlloc(&v)))
            .unwrap_or_else(|| "기본 출력 장치".into());
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        if let Some(v) = level {
            if !v.is_finite() {
                return Err(windows::Win32::Foundation::E_INVALIDARG.into());
            }
            let v = v.clamp(0., 1.);
            volume.SetMasterVolumeLevelScalar(v as _, std::ptr::null())?;
            // At nothing some devices still whisper, and one that is turned up wants to be heard.
            volume.SetMute(v == 0., std::ptr::null())?;
        }
        if let Some(m) = mute {
            volume.SetMute(m, std::ptr::null())?
        }
        Ok(Audio {
            device: name,
            level: Some(volume.GetMasterVolumeLevelScalar()?.into()),
            muted: Some(volume.GetMute()?.as_bool()),
        })
    }
}
/// The other way around. Answers whether the microphone is silent now.
pub fn switch_mic() -> AppResult<bool> {
    crate::apps::shell(|_| {
        // SAFETY: all interfaces stay in the initialized apartment, with no event context.
        let now = || unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let volume: IAudioEndpointVolume =
                devices.GetDefaultAudioEndpoint(eCapture, eCommunications)?.Activate(CLSCTX_ALL, None)?;
            let silent = !volume.GetMute()?.as_bool();
            volume.SetMute(silent, std::ptr::null())?;
            windows::core::Result::Ok(volume.GetMute()?.as_bool())
        };
        now().map_err(|_| AppError::unsupported("사용 중인 마이크를 찾을 수 없습니다."))
    })
}
