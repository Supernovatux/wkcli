# cpal 0.18.2, patched for wkcli on Android (Termux)

Upstream cpal's AAudio host uses `ndk_context` to call Java APIs. That context only exists
inside an Android app (an Activity/Service), so a terminal program started from Termux
panics with `android context was not initialized` when it opens the output stream.

Changes, all in `src/host/aaudio/java_interface/`:

- `audio_manager.rs`: `AudioManager::get_mixer_bursts()` reads the `aaudio.mixer_bursts`
  system property through bionic's `__system_property_get` instead of
  `android.os.SystemProperties` via JNI. Same default (2) when the property is unset.
- `devices_info.rs`: `AudioDeviceInfo::request()` returns `Err` without touching JNI.
  The host already falls back to the default device in that case.
- `audio_features.rs`: `AudioFeature::has()` returns `Err` without touching JNI.

Everything else is the published crate unchanged. Drop this patch (and the
`[patch.crates-io]` entry in the top-level Cargo.toml) once cpal can run without a Java context.
