//! Current-user Open With registration; existing default handlers are untouched.

use super::*;
use ::windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    core::{HSTRING, h},
};
use std::ptr;
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_NONE, REG_OPTION_NON_VOLATILE,
        REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegDeleteTreeW, RegSetValueExW,
    },
};

const BASE: &str = r"Software\Classes";
const PROGID: &str = "Shotlet.Image";
const MARKER: &str = "Shotlet associations v1";
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
fn check(code: u32) -> Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code as i32))
            .context("Current-user association registry operation failed")
    }
}
fn open(path: &str, write: bool, create: bool) -> Result<Option<Key>> {
    let path = wide(path);
    let mut key = ptr::null_mut();
    let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
    let result = unsafe {
        if create {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                ptr::null(),
                &mut key,
                ptr::null_mut(),
            )
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key)
        }
    };
    if !create && matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    check(result)?;
    Ok(Some(Key(key)))
}
#[derive(Clone)]
struct Value {
    path: String,
    name: String,
    kind: u32,
    bytes: Vec<u8>,
}
fn string(path: String, name: &str, value: &str) -> Value {
    Value {
        path,
        name: name.into(),
        kind: REG_SZ,
        bytes: wide(value).into_iter().flat_map(u16::to_le_bytes).collect(),
    }
}
#[derive(PartialEq)]
enum State {
    Missing,
    Owned,
    Conflict,
}
fn inspect(value: &Value) -> Result<State> {
    let Some(key) = open(&value.path, false, false)? else {
        return Ok(State::Missing);
    };
    let name = wide(&value.name);
    let mut kind = 0;
    let mut length = 0;
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            ptr::null_mut(),
            &mut length,
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(State::Missing);
    }
    check(code)?;
    if kind != value.kind || length as u64 > MAX_ENTRY || length as usize != value.bytes.len() {
        return Ok(State::Conflict);
    }
    let mut bytes = vec![0; length as usize];
    let expected = length;
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            bytes.as_mut_ptr(),
            &mut length,
        )
    };
    if code == ERROR_MORE_DATA {
        return Ok(State::Conflict);
    }
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(State::Missing);
    }
    check(code)?;
    Ok(
        if kind == value.kind && length == expected && bytes == value.bytes {
            State::Owned
        } else {
            State::Conflict
        },
    )
}
fn set(value: &Value) -> Result<()> {
    let key = open(&value.path, true, true)?.unwrap();
    let name = wide(&value.name);
    check(unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            value.kind,
            value.bytes.as_ptr(),
            value.bytes.len() as u32,
        )
    })
}
fn remove(value: &Value) -> Result<()> {
    let Some(key) = open(&value.path, true, false)? else {
        return Ok(());
    };
    let name = wide(&value.name);
    let result = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
    if result == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(result)
    }
}
fn values(base: &str, executable: &Path) -> Result<Vec<Value>> {
    ensure!(
        executable.is_absolute(),
        "Association executable must be absolute"
    );
    let path = executable
        .to_str()
        .context("Association executable must be UTF-8")?;
    ensure!(
        !path.contains('"') && !path.chars().any(char::is_control) && path.len() <= 4096,
        "Invalid association executable path"
    );
    let prog = format!("{base}\\{PROGID}");
    let mut result = vec![
        string(prog.clone(), "ManagedBy", MARKER),
        string(prog.clone(), "", "Shotlet image"),
        string(
            format!("{prog}\\shell\\open\\command"),
            "",
            &format!("\"{path}\" --open \"%1\""),
        ),
        string(
            format!("{base}\\AppUserModelId\\{ID}"),
            "DisplayName",
            "Shotlet",
        ),
    ];
    for extension in [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff"] {
        result.push(Value {
            path: format!("{base}\\{extension}\\OpenWithProgids"),
            name: PROGID.into(),
            kind: REG_NONE,
            bytes: Vec::new(),
        });
    }
    Ok(result)
}
fn manage(action: &str, entries: &[Value]) -> Result<&'static str> {
    let states = entries.iter().map(inspect).collect::<Result<Vec<_>>>()?;
    if states.contains(&State::Conflict)
        || (states[0] == State::Missing && states.iter().any(|state| *state != State::Missing))
    {
        if action == "status" {
            return Ok("conflict");
        }
        bail!("Association registration conflicts with existing user values; all values preserved");
    }
    if action == "status" {
        return Ok(if states.iter().all(|state| *state == State::Missing) {
            "disabled"
        } else if states.iter().all(|state| *state == State::Owned) {
            "enabled"
        } else {
            "partial"
        });
    }
    if action == "enable" {
        for (entry, state) in entries.iter().zip(states) {
            if state == State::Missing {
                ensure!(
                    inspect(entry)? == State::Missing,
                    "Association changed before writing; inspect partial status"
                );
                set(entry).context("Association registration may be partial; inspect status")?;
            }
        }
        Ok("enabled")
    } else {
        // Remove the ownership marker last so retry can identify a partial removal.
        for entry in entries.iter().skip(1).chain(entries.iter().take(1)) {
            match inspect(entry)? {
                State::Missing => {}
                State::Owned => {
                    remove(entry).context("Association removal may be partial; inspect status")?
                }
                State::Conflict => {
                    bail!("Association changed before removal; remaining values preserved")
                }
            }
        }
        Ok("disabled")
    }
}
pub(super) fn associations(action: &str) -> Result<serde_json::Value> {
    let expected = values(BASE, &std::env::current_exe()?.canonicalize()?)?;
    let status = manage(action, &expected)?;
    if action != "status" {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHChangeNotify(
                event: i32,
                flags: u32,
                item1: *const std::ffi::c_void,
                item2: *const std::ffi::c_void,
            );
        }
        unsafe {
            SHChangeNotify(0x08000000, 0, ptr::null(), ptr::null());
        }
    }
    Ok(
        serde_json::json!({"action":action,"scope":"user_open_with","status":status,"registry_scope":"HKEY_CURRENT_USER\\Software\\Classes","default_handlers":"unchanged"}),
    )
}

const MENU: &str = "Shotlet.Upload";
const MENU_MARKER: &str = "Shotlet upload menu v1";

/// The menu entry for files and the one for folders, each with its marker first.
fn menu_values(base: &str, executable: &Path, label: &str) -> Result<[(String, Vec<Value>); 2]> {
    let path = executable.to_str().context("The program path must be UTF-8")?;
    ensure!(
        executable.is_absolute() && !path.contains('"') && !path.chars().any(char::is_control),
        "Invalid program path"
    );
    // Windows adds this prefix to a canonical path; the Explorer cannot read icons through it.
    let path = path.strip_prefix(r"\\?\").filter(|path| !path.starts_with("UNC")).unwrap_or(path);
    Ok(["*", "Directory"].map(|kind| {
        let key = format!("{base}\\{kind}\\shell\\{MENU}");
        let values = vec![
            string(key.clone(), "ManagedBy", MENU_MARKER),
            string(format!("{key}\\command"), "", &format!("\"{path}\" --upload \"%1\"")),
            string(key.clone(), "", label),
            string(key.clone(), "Icon", &format!("\"{path}\",0")),
        ];
        (key, values)
    }))
}

/// Another copy of the program may own the entry; enabling takes it over, disabling leaves it.
fn manage_menu(action: &str, menus: &[(String, Vec<Value>)]) -> Result<&'static str> {
    let mut enabled = 0;
    for (key, values) in menus {
        let marker = inspect(&values[0])?;
        if marker != State::Owned && open(key, false, false)?.is_some() {
            ensure!(action == "status", "Another program uses the name of this menu entry");
            return Ok("conflict");
        }
        let current = marker == State::Owned && inspect(&values[1])? == State::Owned;
        match action {
            "enable" => values.iter().try_for_each(set)?,
            "disable" if current => {
                check(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) })?
            }
            _ => enabled += usize::from(current),
        }
    }
    Ok(match action {
        "enable" => "enabled",
        "status" if enabled == menus.len() => "enabled",
        _ => "disabled",
    })
}

/// Takes `status`, `enable` or `disable`. Existing entries of other programs stay untouched.
pub(crate) fn explorer_menu(action: &str, label: &str) -> Result<&'static str> {
    if app_core::from_store() {
        // Windows keeps registry entries of a Store app to itself, so the Explorer never sees them.
        ensure!(action == "status", "The Microsoft Store version cannot add a menu entry");
        return Ok("blocked");
    }
    manage_menu(action, &menu_values(BASE, &std::env::current_exe()?.canonicalize()?, label)?)
}

fn select_notification_id(
    application: Option<String>,
    package_absent: bool,
    registered: bool,
) -> Result<String> {
    if let Some(application) = application {
        ensure!(
            !application.is_empty()
                && application.len() <= 2048
                && !application.chars().any(char::is_control),
            "Invalid native application identity"
        );
        return Ok(application);
    }
    ensure!(
        package_absent,
        "Packaged notification identity is unavailable"
    );
    ensure!(
        registered,
        "Unpackaged notification identity is not registered; enable desktop associations first"
    );
    Ok(ID.into())
}

pub(super) fn notification_id() -> Result<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentApplicationUserModelId(length: *mut u32, identity: *mut u16) -> i32;
        fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32;
    }
    let mut length = 0;
    let status = unsafe { GetCurrentApplicationUserModelId(&mut length, ptr::null_mut()) };
    if status == 122 {
        ensure!(
            (2..=1024).contains(&length),
            "Native application identity exceeds its limit"
        );
        let mut identity = vec![0u16; length as usize];
        ensure!(
            unsafe { GetCurrentApplicationUserModelId(&mut length, identity.as_mut_ptr()) } == 0,
            "Could not read native application identity"
        );
        ensure!(
            length as usize == identity.len()
                && identity.last() == Some(&0)
                && !identity[..identity.len() - 1].contains(&0),
            "Invalid native application identity"
        );
        let application = String::from_utf16(&identity[..identity.len() - 1])
            .context("Native application identity is not Unicode")?;
        return select_notification_id(Some(application), false, false);
    }
    ensure!(
        status == 15703 || status == 15700,
        "Could not query native application identity"
    );
    let package_absent =
        unsafe { GetCurrentPackageFullName(&mut length, ptr::null_mut()) } == 15700;
    let registered = inspect(&string(
        format!("{BASE}\\AppUserModelId\\{ID}"),
        "DisplayName",
        "Shotlet",
    ))? == State::Owned
        && inspect(&string(format!("{BASE}\\{PROGID}"), "ManagedBy", MARKER))? == State::Owned;
    select_notification_id(None, package_absent, registered)
}

fn toast_document(title: &str, body: &str) -> ::windows::core::Result<XmlDocument> {
    let document = XmlDocument::new()?;
    document.LoadXml(h!(
        r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual></toast>"#
    ))?;
    let fields = document.GetElementsByTagName(h!("text"))?;
    // User text enters only through XML text nodes, never through markup.
    for (index, value) in [title, body].into_iter().enumerate() {
        fields
            .Item(index as u32)?
            .AppendChild(&document.CreateTextNode(&HSTRING::from(value))?)?;
    }
    Ok(document)
}

/// Submit through WinRT on a worker, so an unresponsive notification platform cannot
/// hold this command beyond its deadline. Errors never contain the message text.
pub(super) fn notify(title: &str, body: &str) -> Result<()> {
    let identity = HSTRING::from(notification_id()?);
    let (title, body) = (title.to_owned(), body.to_owned());
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let submit = || {
            let toast = ToastNotification::CreateToastNotification(&toast_document(&title, &body)?)?;
            ToastNotificationManager::CreateToastNotifierWithId(&identity)?.Show(&toast)
        };
        let _ = sender.send(submit().map_err(|error| error.code()));
    });
    match receiver.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(code)) => bail!("Notification was not confirmed submitted ({code})"),
        Err(_) => bail!("Notification was not confirmed submitted before its deadline"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn toast_text_stays_data_and_never_becomes_markup() {
        let (title, body) = ("A $`<text>", "B<&\"'\nsecond");
        let document = toast_document(title, body).unwrap();
        let fields = document.GetElementsByTagName(h!("text")).unwrap();
        assert_eq!(fields.Length().unwrap(), 2);
        assert_eq!(fields.Item(0).unwrap().InnerText().unwrap(), title);
        assert_eq!(fields.Item(1).unwrap().InnerText().unwrap(), body);
    }
    #[test]
    fn notifications_keep_packaged_aumid_and_require_registered_unpacked_identity() {
        assert_eq!(
            select_notification_id(
                Some("net.shotlet.shotlet_abcd123!Shotlet".into()),
                false,
                false
            )
            .unwrap(),
            "net.shotlet.shotlet_abcd123!Shotlet"
        );
        assert!(select_notification_id(None, false, true).is_err());
        assert!(select_notification_id(None, true, false).is_err());
        assert_eq!(select_notification_id(None, true, true).unwrap(), ID);
    }
    #[test]
    fn isolated_registry_registration_preserves_conflicts_and_other_values() {
        let base = format!(
            r"Software\ShotletTests\Associations\{}",
            uuid::Uuid::new_v4()
        );
        let expected = values(&base, Path::new(r"C:\A folder\shotlet.exe")).unwrap();
        assert_eq!(manage("status", &expected).unwrap(), "disabled");
        assert_eq!(manage("enable", &expected).unwrap(), "enabled");
        assert_eq!(manage("enable", &expected).unwrap(), "enabled");
        assert_eq!(manage("status", &expected).unwrap(), "enabled");
        let foreign = string(expected[4].path.clone(), "Other.Application", "unchanged");
        set(&foreign).unwrap();
        assert_eq!(manage("disable", &expected).unwrap(), "disabled");
        assert!(inspect(&foreign).unwrap() == State::Owned);
        manage("enable", &expected).unwrap();
        let mut edited = expected[2].clone();
        edited.bytes = wide("foreign command")
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        set(&edited).unwrap();
        assert_eq!(manage("status", &expected).unwrap(), "conflict");
        assert!(manage("disable", &expected).is_err());
        assert!(inspect(&edited).unwrap() == State::Owned);
        unsafe {
            assert_eq!(
                RegDeleteTreeW(HKEY_CURRENT_USER, wide(&base).as_ptr()),
                ERROR_SUCCESS
            );
        }
    }
    #[test]
    fn the_upload_menu_follows_its_program_and_leaves_others_alone() {
        let base = format!(r"Software\ShotletTests\Menu\{}", uuid::Uuid::new_v4());
        let menu = |program: &str, label| menu_values(&base, Path::new(program), label).unwrap();
        let mine = menu(r"\\?\C:\A folder\shotlet.exe", "Upload");
        assert!(mine[0].1[1] .bytes == string(String::new(), "", r#""C:\A folder\shotlet.exe" --upload "%1""#).bytes);
        assert_eq!(manage_menu("status", &mine).unwrap(), "disabled");
        assert_eq!(manage_menu("disable", &mine).unwrap(), "disabled");
        assert_eq!(manage_menu("enable", &mine).unwrap(), "enabled");
        // Another language is still the same entry.
        let german = menu(r"C:\A folder\shotlet.exe", "Hochladen");
        assert_eq!(manage_menu("status", &german).unwrap(), "enabled");
        assert_eq!(manage_menu("enable", &german).unwrap(), "enabled");
        assert!(inspect(&german[1].1[2]).unwrap() == State::Owned);
        // Removing another copy keeps the entry; that copy can take it over.
        let moved = menu(r"D:\shotlet.exe", "Upload");
        assert_eq!(manage_menu("status", &moved).unwrap(), "disabled");
        assert_eq!(manage_menu("disable", &moved).unwrap(), "disabled");
        assert_eq!(manage_menu("status", &mine).unwrap(), "enabled");
        assert_eq!(manage_menu("enable", &moved).unwrap(), "enabled");
        assert_eq!(manage_menu("disable", &moved).unwrap(), "disabled");
        assert!(open(&moved[0].0, false, false).unwrap().is_none());

        set(&string(mine[1].0.clone(), "", "foreign")).unwrap();
        assert_eq!(manage_menu("status", &mine).unwrap(), "conflict");
        assert!(manage_menu("disable", &mine).is_err());
        assert!(open(&mine[1].0, false, false).unwrap().is_some());
        assert_eq!(
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&base).as_ptr()) },
            ERROR_SUCCESS
        );
    }
    #[test]
    fn command_quotes_one_path_and_one_file_argument() {
        let expected = values(BASE, Path::new(r"C:\space $`% &\shotlet.exe")).unwrap();
        let command = String::from_utf16(
            &expected[2]
                .bytes
                .as_chunks()
                .0
                .iter()
                .map(|bytes| u16::from_le_bytes(*bytes))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            command,
            "\"C:\\space $`% &\\shotlet.exe\" --open \"%1\"\0"
        );
        assert!(values(BASE, Path::new("relative.exe")).is_err());
        assert!(values(BASE, Path::new("C:\\a\n.exe")).is_err());
    }
}
