use anyhow::{Result, ensure};
use jiff::civil::DateTime;

/// Wall-clock time of this computer, asked from the system once per saved picture.
fn local_now() -> DateTime {
    system_local_time()
        .unwrap_or_else(|| jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::now()))
}

fn system_local_time() -> Option<DateTime> {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: the system fills this plain structure completely.
        let now = unsafe {
            let mut now = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
            now
        };
        civil(
            i32::from(now.wYear),
            i32::from(now.wMonth),
            i32::from(now.wDay),
            i32::from(now.wHour),
            i32::from(now.wMinute),
            i32::from(now.wSecond),
            i32::from(now.wMilliseconds) * 1_000_000,
        )
    }
    #[cfg(unix)]
    {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let seconds = elapsed.as_secs() as libc::time_t;
        // SAFETY: both pointers are valid for the call and the result lives on this stack.
        unsafe {
            let mut now: libc::tm = std::mem::zeroed();
            (!libc::localtime_r(&seconds, &mut now).is_null())
                .then(|| {
                    civil(
                        now.tm_year + 1900,
                        now.tm_mon + 1,
                        now.tm_mday,
                        now.tm_hour,
                        now.tm_min,
                        now.tm_sec,
                        elapsed.subsec_nanos() as i32,
                    )
                })
                .flatten()
        }
    }
}

fn civil(
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
    nanos: i32,
) -> Option<DateTime> {
    DateTime::new(
        year as i16,
        month as i8,
        day as i8,
        hour as i8,
        minute as i8,
        second.min(59) as i8,
        nanos,
    )
    .ok()
}

/// Puts a capture into a folder named after the current month, once.
pub fn month_folder(path: &std::path::Path) -> std::path::PathBuf {
    let month = local_now().strftime("%Y-%m").to_string();
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if parent.file_name() != Some(month.as_ref()) => {
            parent.join(month).join(name)
        }
        _ => path.to_path_buf(),
    }
}

pub fn validate_capture_name_template(template: &str) -> Result<()> {
    ensure!(
        template.len() <= 96,
        "The filename template must be at most 96 UTF-8 bytes"
    );
    let literal = template.replace("{date}", "").replace("{time}", "");
    ensure!(
        literal
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')),
        "Use letters, digits, spaces, - or _, and {{date}}/{{time}} only; no paths or extension"
    );
    Ok(())
}

/// Explicit automatic save only; call on the output worker, not during capture/preview.
pub fn capture_file_name(template: &str) -> Result<Option<String>> {
    validate_capture_name_template(template)?;
    let template = template.trim();
    if template.is_empty() {
        return Ok(None);
    }
    file_name_at(template, local_now(), uuid::Uuid::new_v4()).map(Some)
}

fn file_name_at(template: &str, time: DateTime, id: uuid::Uuid) -> Result<String> {
    let stem = template
        .replace("{date}", &time.strftime("%Y-%m-%d").to_string())
        .replace("{time}", &time.strftime("%H-%M-%S-%3f").to_string());
    let name = format!("{stem}-{id}.png");
    ensure!(name.len() <= 240, "The expanded filename is too long");
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_stay_single_component_bounded_unique_and_predictable() -> Result<()> {
        let time = "2026-11-12T18:04:05.123Z".parse::<jiff::Timestamp>()?;
        let time = jiff::tz::TimeZone::UTC.to_datetime(time);
        let once = month_folder(std::path::Path::new("shots/a.png"));
        assert_eq!(once.components().count(), 3);
        assert_eq!(month_folder(&once), once);
        assert_eq!(
            file_name_at("Shot-{date}_{time}", time, uuid::Uuid::nil())?,
            "Shot-2026-11-12_18-04-05-123-00000000-0000-0000-0000-000000000000.png"
        );
        assert!(capture_file_name("")?.is_none());
        for template in [
            "Screenshot",
            "Büro_{date}",
            "CON",
            "LPT1",
            &"{time}".repeat(16),
        ] {
            validate_capture_name_template(template)?;
            let first = capture_file_name(template)?.unwrap();
            assert_ne!(first, capture_file_name(template)?.unwrap());
            assert!(first.len() <= 240);
            assert_eq!(std::path::Path::new(&first).components().count(), 1);
            assert!(first.ends_with(".png"));
        }
        for template in [
            "../Shot",
            "a/b",
            "a\\b",
            "C:shot",
            "shot.png",
            "{unknown}",
            "{date",
            "bad\nname",
            "a*",
            &"x".repeat(97),
        ] {
            assert!(capture_file_name(template).is_err(), "{template:?}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "short optimized filename metadata timing; no files, images or native capture"]
    fn filename_template_cost() -> Result<()> {
        for template in ["", "Shot-{date}_{time}"] {
            let mut samples = Vec::with_capacity(1000);
            for _ in 0..1000 {
                let started = std::time::Instant::now();
                std::hint::black_box(capture_file_name(template)?);
                samples.push(started.elapsed());
            }
            samples.sort_unstable();
            eprintln!(
                "Filename template enabled={}: p95={:?}; 1000 synthetic metadata calls; excludes filesystem/capture/presentation",
                !template.is_empty(),
                samples[949]
            );
        }
        Ok(())
    }
}
