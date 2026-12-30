//! Shared-mode audio. Only this stream's samples change gain.
use windows::Win32::{Media::Audio::*, System::Com::*, UI::Input::KeyboardAndMouse::*};
pub fn adapter_keys() -> u8 {
    [VK_RETURN, VK_SPACE, VK_VOLUME_DOWN, VK_VOLUME_UP, VK_VOLUME_MUTE].iter().enumerate().fold(0, |bits, (i, k)| {
        // SAFETY: reads only the high bit of the five acknowledgement keys.
        bits | (u8::from(unsafe { GetAsyncKeyState(k.0.into()) } < 0) << i)
    })
}

pub fn ring(gain: f32) {
    // SAFETY: this worker owns the apartment, stream and render buffer for one pulse.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        if play(gain).is_err() {
            let _ = ol_core::PlatformAdapter::chime(&crate::WinAdapter::default());
        }
        CoUninitialize();
    }
}

fn play(gain: f32) -> windows::core::Result<()> {
    // SAFETY: PCM format and frame count match the slice. Shared engine converts to the endpoint mix.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient2 = device.Activate(CLSCTX_ALL, None)?;
        let props = AudioClientProperties {
            cbSize: std::mem::size_of::<AudioClientProperties>() as u32,
            eCategory: AudioCategory_Communications,
            ..Default::default()
        };
        client.SetClientProperties(&props)?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 96000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            5_000_000,
            0,
            &fmt,
            None,
        )?;
        let output: IAudioRenderClient = client.GetService()?;
        let frames = client.GetBufferSize()?.min(19200);
        let samples = std::slice::from_raw_parts_mut(output.GetBuffer(frames)?.cast::<i16>(), frames as usize);
        for (i, x) in samples.iter_mut().enumerate() {
            let t = i as f32 / 48000.;
            let envelope = (t * 60.).min(1.) * (1. - t / 0.4).powi(2);
            *x = (15000. * gain * envelope * (std::f32::consts::TAU * 740. * t).sin()) as i16;
        }
        output.ReleaseBuffer(frames, 0)?;
        client.Start()?;
        std::thread::sleep(std::time::Duration::from_millis(450));
        client.Stop()
    }
}
