use crate::upload::UploadAuthentication;
use anyhow::Result;
use anyhow::ensure;
use zeroize::Zeroizing;

pub(crate) fn validate_managed_target(target: &str) -> Result<()> {
    ensure!(
        target.len() <= 4096 && !target.chars().any(char::is_control),
        "Credential target is invalid"
    );
    let remainder = target
        .strip_prefix("Screenshots/upload/")
        .ok_or_else(|| anyhow::anyhow!("Credential target is invalid"))?;
    let (origin, reference) = remainder
        .rsplit_once('/')
        .ok_or_else(|| anyhow::anyhow!("Credential target is invalid"))?;
    ensure!(
        !reference.is_empty()
            && reference.len() <= 64
            && reference
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)),
        "Credential reference is invalid"
    );
    let url =
        reqwest::Url::parse(origin).map_err(|_| anyhow::anyhow!("Credential origin is invalid"))?;
    ensure!(
        url.scheme() == "https" && url.origin().ascii_serialization() == origin,
        "Credential target requires a canonical HTTPS origin"
    );
    Ok(())
}

fn bearer_header(token: &str) -> Result<reqwest::header::HeaderValue> {
    ensure!(
        !token.is_empty()
            && token.len() <= 2560
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte)),
        "Stored upload credential is not a valid bounded Bearer token"
    );
    let text = Zeroizing::new(format!("Bearer {token}"));
    let mut header = reqwest::header::HeaderValue::from_str(&text)?;
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::native_credentials as native;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(crate) fn read_header(
    target: &str,
    authentication: UploadAuthentication,
) -> Result<reqwest::header::HeaderValue> {
    validate_managed_target(target)?;
    let payload = native::read(target)?;
    header_from_payload(&payload, authentication)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn read_header_with_check(
    target: &str,
    authentication: UploadAuthentication,
    check: &crate::NativeCaptureCheck<'_>,
) -> Result<reqwest::header::HeaderValue> {
    validate_managed_target(target)?;
    let payload = native::execute(
        crate::NativeCredentialCall::Read {
            target: target.into(),
        },
        check,
    )?;
    header_from_payload(&payload, authentication)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn save(
    target: &str,
    authentication: UploadAuthentication,
    username: &str,
    secret: &str,
) -> Result<()> {
    validate_managed_target(target)?;
    let payload = credential_payload(authentication, username, secret)?;
    native::write(target, &payload)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn delete(target: &str) -> Result<()> {
    validate_managed_target(target)?;
    native::remove(target)
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) fn read_header(
    _: &str,
    _: UploadAuthentication,
) -> Result<reqwest::header::HeaderValue> {
    anyhow::bail!("Upload credential lookup is not implemented on this platform")
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) fn save(_: &str, _: UploadAuthentication, _: &str, _: &str) -> Result<()> {
    anyhow::bail!("Upload credential storage is not implemented on this platform")
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) fn delete(_: &str) -> Result<()> {
    anyhow::bail!("Upload credential storage is not implemented on this platform")
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
const PAYLOAD_PREFIX: &[u8] = b"screenshots-upload-v1\0";
#[cfg(any(target_os = "linux", target_os = "macos", test))]
const MAX_PAYLOAD_BYTES: usize = 8192;

#[cfg(any(target_os = "linux", target_os = "macos", test))]
pub(crate) fn credential_payload(
    authentication: UploadAuthentication,
    username: &str,
    secret: &str,
) -> Result<Zeroizing<Vec<u8>>> {
    let username = if matches!(authentication, UploadAuthentication::Basic) {
        username.trim()
    } else {
        "token"
    };
    if matches!(authentication, UploadAuthentication::Basic) {
        let _ = basic_header(username, secret)?;
    } else {
        let _ = credential_header(secret, authentication)?;
    }
    let mut payload = Zeroizing::new(Vec::with_capacity(
        PAYLOAD_PREFIX.len() + username.len() + 1 + secret.len(),
    ));
    payload.extend_from_slice(PAYLOAD_PREFIX);
    payload.extend_from_slice(username.as_bytes());
    payload.push(0);
    payload.extend_from_slice(secret.as_bytes());
    ensure!(
        payload.len() <= MAX_PAYLOAD_BYTES,
        "Upload credential exceeds its storage limit"
    );
    Ok(payload)
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn header_from_payload(
    payload: &[u8],
    authentication: UploadAuthentication,
) -> Result<reqwest::header::HeaderValue> {
    ensure!(
        payload.len() <= MAX_PAYLOAD_BYTES,
        "Stored upload credential exceeds its storage limit"
    );
    let body = payload
        .strip_prefix(PAYLOAD_PREFIX)
        .ok_or_else(|| anyhow::anyhow!("Stored upload credential has an unsupported format"))?;
    let separator = body
        .iter()
        .position(|byte| *byte == 0)
        .ok_or_else(|| anyhow::anyhow!("Stored upload credential has an invalid format"))?;
    let username = std::str::from_utf8(&body[..separator])
        .map_err(|_| anyhow::anyhow!("Stored upload username is not valid UTF-8"))?;
    let secret = std::str::from_utf8(&body[separator + 1..])
        .map_err(|_| anyhow::anyhow!("Stored upload secret is not valid UTF-8"))?;
    if matches!(authentication, UploadAuthentication::Basic) {
        basic_header(username, secret)
    } else {
        credential_header(secret, authentication)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn read_header(
    target: &str,
    authentication: UploadAuthentication,
) -> Result<reqwest::header::HeaderValue> {
    use windows_sys::Win32::Security::Credentials::*;
    use zeroize::Zeroize;
    validate_managed_target(target)?;
    struct Credential(*mut CREDENTIALW);
    impl Drop for Credential {
        fn drop(&mut self) {
            unsafe {
                let value = &*self.0;
                if !value.CredentialBlob.is_null()
                    && value.CredentialBlobSize <= CRED_MAX_CREDENTIAL_BLOB_SIZE
                {
                    std::slice::from_raw_parts_mut(
                        value.CredentialBlob,
                        value.CredentialBlobSize as usize,
                    )
                    .zeroize();
                }
                CredFree(self.0.cast());
            }
        }
    }
    let name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut pointer = std::ptr::null_mut();
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pointer) } == 0 {
        anyhow::bail!(
            "No readable Windows upload credential for this HTTPS origin (OS error {})",
            std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or_default()
        );
    }
    ensure!(!pointer.is_null(), "Windows returned no upload credential");
    let value = Credential(pointer);
    let credential = unsafe { &*value.0 };
    ensure!(
        !credential.CredentialBlob.is_null()
            && credential.CredentialBlobSize > 0
            && credential.CredentialBlobSize <= CRED_MAX_CREDENTIAL_BLOB_SIZE
            && credential.CredentialBlobSize % 2 == 0,
        "Stored upload credential must be a UTF-16 password"
    );
    let bytes = unsafe {
        std::slice::from_raw_parts(
            credential.CredentialBlob,
            credential.CredentialBlobSize as usize,
        )
    };
    let mut units = Zeroizing::new(
        bytes
            .as_chunks::<2>().0.iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    );
    if units.last() == Some(&0) {
        units.pop();
    }
    let token = Zeroizing::new(
        String::from_utf16(&units)
            .map_err(|_| anyhow::anyhow!("Stored upload credential is not valid UTF-16"))?,
    );
    if matches!(authentication, UploadAuthentication::Basic) {
        ensure!(
            !credential.UserName.is_null(),
            "Basic authentication requires a stored username"
        );
        let mut length = 0;
        // CredReadW owns this NUL-terminated native string until the guard frees it.
        while length <= CRED_MAX_USERNAME_LENGTH as usize
            && unsafe { *credential.UserName.add(length) } != 0
        {
            length += 1;
        }
        ensure!(
            length > 0 && length <= CRED_MAX_USERNAME_LENGTH as usize,
            "Stored Basic username is empty or too long"
        );
        let username = Zeroizing::new(
            String::from_utf16(unsafe { std::slice::from_raw_parts(credential.UserName, length) })
                .map_err(|_| anyhow::anyhow!("Stored Basic username is not valid UTF-16"))?,
        );
        return basic_header(&username, &token);
    }
    credential_header(&token, authentication)
}

#[cfg(target_os = "windows")]
pub(crate) fn save(
    target: &str,
    authentication: UploadAuthentication,
    username: &str,
    secret: &str,
) -> Result<()> {
    use windows_sys::Win32::Security::Credentials::*;
    use zeroize::Zeroize;
    let username = if matches!(authentication, UploadAuthentication::Basic) {
        username.trim()
    } else {
        "token"
    };
    match authentication {
        UploadAuthentication::Bearer => {
            let _ = bearer_header(secret)?;
        }
        UploadAuthentication::ApiKey => {
            let _ = credential_header(secret, authentication)?;
        }
        UploadAuthentication::Basic => {
            let _ = basic_header(username, secret)?;
        }
    }
    validate_managed_target(target)?;
    let mut name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut password: Zeroizing<Vec<u16>> = Zeroizing::new(secret.encode_utf16().collect());
    ensure!(
        !password.is_empty()
            && password.len().saturating_mul(2) <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize,
        "Upload credential exceeds the Windows password size limit"
    );
    let mut account: Zeroizing<Vec<u16>> =
        Zeroizing::new(username.encode_utf16().chain(Some(0)).collect());
    ensure!(
        account.len() > 1 && account.len() - 1 <= CRED_MAX_USERNAME_LENGTH as usize,
        "Stored Basic username is empty or too long"
    );
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: (password.len() * 2) as u32,
        CredentialBlob: password.as_mut_ptr().cast(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: account.as_mut_ptr(),
        ..Default::default()
    };
    let written = unsafe { CredWriteW(&credential, 0) };
    password.zeroize();
    account.zeroize();
    ensure!(
        written != 0,
        "Could not save the Windows upload credential (OS error {})",
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or_default()
    );
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn delete(target: &str) -> Result<()> {
    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::*;
    validate_managed_target(target)?;
    let name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
        return Ok(());
    }
    anyhow::bail!(
        "Could not remove the Windows upload credential (OS error {})",
        error.raw_os_error().unwrap_or_default()
    )
}

fn basic_header(username: &str, password: &str) -> Result<reqwest::header::HeaderValue> {
    use base64::Engine;
    ensure!(
        !username.is_empty() && !username.contains(':') && !username.chars().any(char::is_control),
        "Basic username must be nonempty and contain no colon or control characters"
    );
    ensure!(
        !password.is_empty() && !password.chars().any(char::is_control),
        "Basic password must be nonempty and contain no control characters"
    );
    ensure!(
        username
            .len()
            .saturating_add(password.len())
            .saturating_add(1)
            <= 4096,
        "Combined Basic credentials exceed 4096 UTF-8 bytes"
    );
    let plain = Zeroizing::new(format!("{username}:{password}"));
    let encoded =
        Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(plain.as_bytes()));
    let text = Zeroizing::new(format!("Basic {}", encoded.as_str()));
    let mut header = reqwest::header::HeaderValue::from_str(&text)?;
    header.set_sensitive(true);
    Ok(header)
}

fn credential_header(
    token: &str,
    authentication: UploadAuthentication,
) -> Result<reqwest::header::HeaderValue> {
    if matches!(authentication, UploadAuthentication::Bearer) {
        return bearer_header(token);
    }
    ensure!(
        matches!(authentication, UploadAuthentication::ApiKey),
        "Basic authentication requires a username and password"
    );
    ensure!(
        !token.is_empty()
            && token.len() <= 2560
            && token.bytes().all(|byte| (0x21..=0x7e).contains(&byte)),
        "Stored API key must be bounded printable ASCII without spaces or controls"
    );
    let mut header = reqwest::header::HeaderValue::from_str(token)?;
    header.set_sensitive(true);
    Ok(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_payload_round_trip_is_bounded_and_reuses_sensitive_headers() {
        for (authentication, username, secret, expected) in [
            (
                UploadAuthentication::Bearer,
                "ignored",
                "token_123",
                "Bearer token_123",
            ),
            (
                UploadAuthentication::ApiKey,
                "ignored",
                "api:key!",
                "api:key!",
            ),
            (
                UploadAuthentication::Basic,
                " user ",
                "päss:word",
                "Basic dXNlcjpww6Rzczp3b3Jk",
            ),
        ] {
            let payload = credential_payload(authentication, username, secret).unwrap();
            let header = header_from_payload(&payload, authentication).unwrap();
            assert!(header.is_sensitive());
            assert_eq!(header.to_str().unwrap(), expected);
        }
        for payload in [
            Vec::new(),
            b"invalid".to_vec(),
            PAYLOAD_PREFIX.to_vec(),
            vec![0; MAX_PAYLOAD_BYTES + 1],
        ] {
            assert!(header_from_payload(&payload, UploadAuthentication::Bearer).is_err());
        }
        let mut invalid_utf8 = PAYLOAD_PREFIX.to_vec();
        invalid_utf8.extend_from_slice(b"token\0\xff");
        assert!(header_from_payload(&invalid_utf8, UploadAuthentication::Bearer).is_err());
        assert!(credential_payload(UploadAuthentication::Basic, "user", "bad\npassword").is_err());
        assert!(
            credential_payload(UploadAuthentication::Bearer, "token", &"x".repeat(2561)).is_err()
        );
    }

    #[test]
    fn native_payloads_can_be_scoped_in_a_fake_store_without_secret_output() {
        let first = "Screenshots/upload/https://first.invalid/main";
        let second = "Screenshots/upload/https://second.invalid/main";
        let mut store = std::collections::HashMap::new();
        store.insert(
            first,
            credential_payload(UploadAuthentication::Bearer, "", "synthetic").unwrap(),
        );
        assert!(!store.contains_key(second));
        assert_eq!(
            header_from_payload(&store[first], UploadAuthentication::Bearer)
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer synthetic"
        );
        assert!(store.remove(first).is_some());
        assert!(store.remove(first).is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn invalid_native_inputs_stop_before_contacting_the_secret_store() {
        assert!(read_header("unrelated", UploadAuthentication::Bearer).is_err());
        assert!(delete("unrelated").is_err());
        assert!(save("unrelated", UploadAuthentication::Bearer, "", "synthetic").is_err());
        assert!(
            save(
                "Screenshots/upload/https://example.invalid/main",
                UploadAuthentication::Bearer,
                "",
                "two words"
            )
            .is_err()
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "creates and removes only a unique synthetic native secret; requires an already-unlocked store, never prompts"]
    fn native_credential_round_trip_is_scoped_and_removed() {
        let target = format!(
            "Screenshots/upload/https://example.invalid/test-{}",
            uuid::Uuid::new_v4()
        );
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = delete(&self.0);
            }
        }
        let _cleanup = Cleanup(target.clone());
        save(&target, UploadAuthentication::Bearer, "", "synthetic-token").unwrap();
        let header = read_header(&target, UploadAuthentication::Bearer).unwrap();
        assert!(header.is_sensitive());
        assert_eq!(header.to_str().unwrap(), "Bearer synthetic-token");
        let missing = target.replace("example.invalid", "other.invalid");
        assert!(read_header(&missing, UploadAuthentication::Bearer).is_err());
        save(
            &target,
            UploadAuthentication::Basic,
            "test-user",
            "synthetic-password",
        )
        .unwrap();
        assert_eq!(
            read_header(&target, UploadAuthentication::Basic).unwrap(),
            basic_header("test-user", "synthetic-password").unwrap()
        );
        delete(&target).unwrap();
        delete(&target).unwrap();
        assert!(read_header(&target, UploadAuthentication::Bearer).is_err());
    }
    #[test]
    fn basic_credentials_encode_unicode_and_keep_header_sensitive() {
        use base64::Engine;
        assert_eq!(UploadAuthentication::Basic.header_name(), "authorization");
        let header = basic_header("upload-user", "päss word:123").unwrap();
        assert!(header.is_sensitive());
        let encoded = header.to_str().unwrap().strip_prefix("Basic ").unwrap();
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap(),
            "upload-user:päss word:123".as_bytes()
        );
        for (user, password) in [
            ("", "password"),
            ("user:name", "password"),
            ("user\nname", "password"),
            ("user", ""),
            ("user", "bad\r\npassword"),
            ("user", &"x".repeat(4096)),
        ] {
            assert!(basic_header(user, password).is_err());
        }
    }

    #[test]
    fn api_keys_are_unprefixed_sensitive_and_reject_injection() {
        assert_eq!(UploadAuthentication::ApiKey.header_name(), "x-api-key");
        let header = credential_header("synthetic:key@v1!", UploadAuthentication::ApiKey).unwrap();
        assert_eq!(header.to_str().unwrap(), "synthetic:key@v1!");
        assert!(header.is_sensitive());
        for value in [
            "",
            "two words",
            "key\r\nx-extra: value",
            "ü",
            &"x".repeat(2561),
        ] {
            assert!(credential_header(value, UploadAuthentication::ApiKey).is_err());
        }
        assert!(credential_header("synthetic:key@v1!", UploadAuthentication::Bearer).is_err());
    }

    #[test]
    fn bearer_tokens_reject_injection_and_are_sensitive() {
        for token in [
            "",
            "bad\r\nInjected",
            "two words",
            "\0",
            "ü",
            &"x".repeat(2561),
        ] {
            assert!(bearer_header(token).is_err());
        }
        let value = bearer_header("synthetic-token_123.abc==").unwrap();
        assert!(value.is_sensitive());
        assert_eq!(value.to_str().unwrap(), "Bearer synthetic-token_123.abc==");
    }

    #[test]
    fn managed_credential_targets_reject_unrelated_or_http_names() {
        for target in [
            "",
            "Windows/other",
            "Screenshots/upload/http://example.invalid/main",
            "Screenshots/upload/https://example.invalid/main\n",
            "Screenshots/upload/https://user:secret@example.invalid/main",
            "Screenshots/upload/https://example.invalid/path/main",
            "Screenshots/upload/https://example.invalid:443/main",
            "Screenshots/upload/https://example.invalid/",
            "Screenshots/upload/https://example.invalid/bad ref",
            &format!(
                "Screenshots/upload/https://example.invalid/{}",
                "x".repeat(5000)
            ),
        ] {
            assert!(validate_managed_target(target).is_err());
        }
        assert!(validate_managed_target("Screenshots/upload/https://example.invalid/main").is_ok());
    }
    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "creates and deletes one uniquely named synthetic Windows credential; no real secrets or networking"]
    fn windows_credential_round_trip_is_scoped_and_removed() {
        use windows_sys::Win32::Security::Credentials::*;
        let target = format!(
            "Screenshots/upload/https://example.invalid/test-{}",
            uuid::Uuid::new_v4()
        );
        let mut name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        struct Cleanup(Vec<u16>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                unsafe {
                    CredDeleteW(self.0.as_ptr(), CRED_TYPE_GENERIC, 0);
                }
            }
        }
        let cleanup = Cleanup(name.clone());
        let mut password: Vec<u16> = "synthetic-upload-token".encode_utf16().collect();
        let mut username: Vec<u16> = "upload-user".encode_utf16().chain(Some(0)).collect();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: (password.len() * 2) as u32,
            CredentialBlob: password.as_mut_ptr().cast(),
            Persist: CRED_PERSIST_SESSION,
            UserName: username.as_mut_ptr(),
            ..Default::default()
        };
        assert_ne!(unsafe { CredWriteW(&credential, 0) }, 0);
        let started = std::time::Instant::now();
        assert_eq!(
            read_header(&target, UploadAuthentication::Bearer)
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer synthetic-upload-token"
        );
        eprintln!(
            "Synthetic Windows credential lookup and Bearer construction: {:?}",
            started.elapsed()
        );
        let api_key = read_header(&target, UploadAuthentication::ApiKey).unwrap();
        assert_eq!(api_key.to_str().unwrap(), "synthetic-upload-token");
        assert!(api_key.is_sensitive());
        let started = std::time::Instant::now();
        let basic = read_header(&target, UploadAuthentication::Basic).unwrap();
        assert!(basic.is_sensitive());
        assert_eq!(
            basic.to_str().unwrap(),
            basic_header("upload-user", "synthetic-upload-token")
                .unwrap()
                .to_str()
                .unwrap()
        );
        eprintln!(
            "Synthetic Windows Basic credential lookup and construction: {:?}",
            started.elapsed()
        );
        assert!(
            read_header(
                &target.replace("example.invalid", "other.invalid"),
                UploadAuthentication::Bearer
            )
            .is_err()
        );
        drop(cleanup);
        assert!(read_header(&target, UploadAuthentication::Bearer).is_err());
    }
}
