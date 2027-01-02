//! Connects the app's S3 and FTP destinations to the transfers the command line already uses.
use anyhow::{Context, Result, bail};
use app_core::{StorageTarget, UploadCancellation};
use std::path::Path;
use zeroize::Zeroizing;

pub(crate) fn install() -> Result<()> {
    app_core::install_storage_backend(app_core::StorageBackend {
        upload,
        delete,
        store_login,
    })
}

fn upload(
    target: &StorageTarget,
    path: &Path,
    extension: &str,
    cancel: UploadCancellation,
    progress: Option<app_core::UploadProgressReporter>,
) -> Result<(String, Option<String>)> {
    match target {
        StorageTarget::S3 { .. } => {
            let profile = target.s3_profile().context("Not an S3 destination")?;
            let result = crate::s3::upload_object(&profile, path, extension, cancel, progress)?;
            let text = |name: &str| result[name].as_str().map(str::to_owned);
            let link = text("url").context("The file is stored but there is no public link")?;
            Ok((link, text("key")))
        }
        StorageTarget::Ftp { .. } => {
            let link = crate::sharing_provider::upload_from_app(
                target, path, extension, cancel, progress,
            )?;
            Ok((link, None))
        }
        StorageTarget::Cloud {} | StorageTarget::Drive(_) => {
            bail!("The cloud has its own transfer")
        }
    }
}

fn delete(target: &StorageTarget, key: &str) -> Result<()> {
    let profile = target.s3_profile().context("Not an S3 destination")?;
    crate::s3::delete_object(&profile, key)
}

fn store_login(target: &StorageTarget, username: &str, secret: &str) -> Result<()> {
    match target {
        StorageTarget::S3 { .. } => {
            let profile = target.s3_profile().context("Not an S3 destination")?;
            let login = Zeroizing::new(serde_json::to_vec(&serde_json::json!({
                "access_key_id": username,
                "secret_access_key": secret,
            }))?);
            app_core::save_s3_credentials(
                &profile.credential_target()?,
                &crate::s3::credential_payload(&login)?,
            )
        }
        StorageTarget::Ftp { .. } => {
            crate::sharing_provider::store_login_from_app(target, username, secret)
        }
        StorageTarget::Cloud {} | StorageTarget::Drive(_) => {
            bail!("The cloud uses the login of its destination")
        }
    }
}
