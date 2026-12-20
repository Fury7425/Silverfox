//! JNI exports for `org.silverfox.mobile.Native` using `jni = 0.22.5`.

use crate::protocol::{ErrorCode, error_json};
use jni::{
    Env, EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    objects::{JClass, JString},
    sys::jstring,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

fn read_jstring(env: &mut Env<'_>, value: &JString<'_>, field: &str, check_path: bool) -> Result<String, String> {
    if value.as_raw().is_null() {
        return Err(error_json(
            ErrorCode::BadRequest,
            &format!("{field} must not be null"),
        ));
    }
    let text = value.try_to_string(env).map_err(|_| {
        error_json(
            ErrorCode::BadRequest,
            &format!("invalid {field} string"),
        )
    })?;
    if check_path && text.contains('\0') {
        return Err(error_json(
            ErrorCode::BadRequest,
            &format!("{field} contains invalid NUL character"),
        ));
    }
    Ok(text)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_silverfox_mobile_Native_catalog<'local>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    profiles: JString<'local>,
) -> jstring {
    unowned_env
        .with_env(|env| -> jni::errors::Result<_> {
            let json = match catch_unwind(AssertUnwindSafe(|| {
                let profiles = match read_jstring(env, &profiles, "profiles", true) {
                    Ok(s) => s,
                    Err(err_json) => return err_json,
                };
                match crate::catalog(Path::new(&profiles)) {
                    Ok(ok_json) | Err(ok_json) => ok_json,
                }
            })) {
                Ok(s) => s,
                Err(_) => error_json(ErrorCode::Internal, "internal native error"),
            };
            env.new_string(json)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
        .into_raw()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_silverfox_mobile_Native_render<'local>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JClass<'local>,
    profiles: JString<'local>,
    input: JString<'local>,
    output: JString<'local>,
    request_json: JString<'local>,
) -> jstring {
    unowned_env
        .with_env(|env| -> jni::errors::Result<_> {
            let json = match catch_unwind(AssertUnwindSafe(|| {
                let profiles = match read_jstring(env, &profiles, "profiles", true) {
                    Ok(s) => s,
                    Err(err_json) => return err_json,
                };
                let input = match read_jstring(env, &input, "input", true) {
                    Ok(s) => s,
                    Err(err_json) => return err_json,
                };
                let output = match read_jstring(env, &output, "output", true) {
                    Ok(s) => s,
                    Err(err_json) => return err_json,
                };
                let request_json = match read_jstring(env, &request_json, "request_json", false) {
                    Ok(s) => s,
                    Err(err_json) => return err_json,
                };
                match crate::render(
                    Path::new(&profiles),
                    Path::new(&input),
                    Path::new(&output),
                    &request_json,
                ) {
                    Ok(ok_json) | Err(ok_json) => ok_json,
                }
            })) {
                Ok(s) => s,
                Err(_) => error_json(ErrorCode::Internal, "internal native error"),
            };
            env.new_string(json)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
        .into_raw()
}
