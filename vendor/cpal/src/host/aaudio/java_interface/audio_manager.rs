use super::{
    utils::{get_system_property, Env, JResult},
    AudioManager,
};

impl AudioManager {
    /// Get the AAudio mixer burst count from system property
    pub fn get_mixer_bursts() -> Result<i32, String> {
        // Patched for non-JNI (Termux CLI) use: read the property via bionic, not Java.
        extern "C" {
            fn __system_property_get(name: *const std::ffi::c_char, value: *mut std::ffi::c_char) -> std::ffi::c_int;
        }
        let mut buf = [0 as std::ffi::c_char; 92];
        let n = unsafe { __system_property_get(c"aaudio.mixer_bursts".as_ptr(), buf.as_mut_ptr()) };
        if n <= 0 { return Ok(2); }
        let v = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy();
        v.trim().parse::<i32>().map_err(|e| e.to_string())
    }
}

#[allow(dead_code)]
fn get_mixer_bursts<'j>(env: &mut Env<'j>) -> JResult<i32> {
    let mixer_bursts = get_system_property(env, "aaudio.mixer_bursts", "2")?;

    let mixer_bursts_string = String::from(mixer_bursts.mutf8_chars(env)?);

    mixer_bursts_string
        .parse::<i32>()
        .map_err(|e| jni::errors::Error::ParseFailed(e.to_string()))
}
