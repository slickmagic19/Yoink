//! "Launch Yoink when Windows starts" — per-user Run key entry.
//!
//! Writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Yoink` = `"<exe path>"`.
//! HKCU needs no admin rights. The registry is the single source of truth, so the
//! Settings dialog reads the real value every time it opens.

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "Yoink";

/// The command stored in the Run value: the quoted executable path.
pub fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

pub fn default_command() -> String {
    match std::env::current_exe() {
        Ok(p) => command_for(&p),
        Err(_) => String::new(),
    }
}

/// True when a Run value with this name exists.
pub fn is_enabled() -> Result<bool, String> {
    read_value(VALUE_NAME).map(|v| v.is_some())
}

/// Creates or removes the Run value as requested.
pub fn set_enabled(on: bool) -> Result<(), String> {
    if on {
        let cmd = default_command();
        if cmd.is_empty() {
            return Err("Could not determine the Yoink executable path".to_owned());
        }
        write_value(VALUE_NAME, &cmd)
    } else {
        delete_value(VALUE_NAME)
    }
}

#[cfg(windows)]
mod imp {
    use super::RUN_KEY;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(access: u32) -> Result<HKEY, String> {
        let sub = wide(RUN_KEY);
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, access, &mut hkey) };
        if rc != ERROR_SUCCESS {
            return Err(format!("Could not open the Windows Run key (error {rc})"));
        }
        if hkey.is_null() {
            return Err("Could not open the Windows Run key".to_owned());
        }
        Ok(hkey)
    }

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    pub fn read_value(name: &str) -> Result<Option<String>, String> {
        let key = Key(open(KEY_QUERY_VALUE)?);
        let value = wide(name);
        let mut ty: u32 = 0;
        let mut bytes: u32 = 0;
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                value.as_ptr(),
                std::ptr::null(),
                &mut ty,
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc != ERROR_SUCCESS {
            return Err(format!("Could not read the startup setting (error {rc})"));
        }
        let mut buf = vec![0u8; bytes.max(2) as usize];
        let mut len = bytes;
        let rc = unsafe {
            RegQueryValueExW(key.0, value.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr(), &mut len)
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("Could not read the startup setting (error {rc})"));
        }
        let units: Vec<u16> = buf[..len as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        Ok(Some(String::from_utf16_lossy(&units[..end])))
    }

    pub fn write_value(name: &str, command: &str) -> Result<(), String> {
        let key = Key(open(KEY_SET_VALUE)?);
        let value = wide(name);
        let data: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * std::mem::size_of::<u16>())
        };
        let rc = unsafe {
            RegSetValueExW(key.0, value.as_ptr(), 0, REG_SZ, bytes.as_ptr(), bytes.len() as u32)
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("Could not update the Windows Run key (error {rc})"));
        }
        Ok(())
    }

    pub fn delete_value(name: &str) -> Result<(), String> {
        let key = Key(open(KEY_SET_VALUE)?);
        let value = wide(name);
        let rc = unsafe { RegDeleteValueW(key.0, value.as_ptr()) };
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("Could not remove the startup entry (error {rc})"))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn read_value(_name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    pub fn write_value(_name: &str, _command: &str) -> Result<(), String> {
        Err("Startup registration is only supported on Windows".to_owned())
    }
    pub fn delete_value(_name: &str) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{delete_value, read_value, write_value};

/// Roundtrip check used by `--selftest`: writes a throwaway value, reads it back
/// and always removes it, leaving the user's Run key clean.
pub fn selfcheck() -> Result<String, String> {
    const TEST_NAME: &str = "YoinkSelftest";
    let cmd = "\"C:\\Users\\Achi\\Yoink\\yoink.exe\"";
    let result = (|| -> Result<(), String> {
        write_value(TEST_NAME, cmd)?;
        let got = read_value(TEST_NAME)?.ok_or_else(|| "written value missing".to_owned())?;
        if got != cmd {
            return Err(format!("read back \"{got}\", expected \"{cmd}\""));
        }
        delete_value(TEST_NAME)?;
        if read_value(TEST_NAME)?.is_some() {
            return Err("value still present after delete".to_owned());
        }
        Ok(())
    })();
    let _ = delete_value(TEST_NAME);
    let real = is_enabled();
    match result {
        Ok(()) => Ok(match real {
            Ok(on) => format!(
                "Run key roundtrip ok (write → read → remove); real \"{VALUE_NAME}\" value is currently {}",
                if on { "present" } else { "absent" }
            ),
            Err(e) => format!("Run key roundtrip ok; real entry unreadable: {e}"),
        }),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_is_quoted_exe_path() {
        let cmd = command_for(std::path::Path::new(r"C:\Program Files\Yoink\yoink.exe"));
        assert_eq!(cmd, "\"C:\\Program Files\\Yoink\\yoink.exe\"");
    }

    #[test]
    fn registry_roundtrip_uses_a_throwaway_value_and_cleans_up() {
        const NAME: &str = "YoinkUnitTest";
        let _ = delete_value(NAME);
        write_value(NAME, "\"C:\\Temp\\yoink.exe\"").unwrap();
        assert_eq!(read_value(NAME).unwrap().as_deref(), Some("\"C:\\Temp\\yoink.exe\""));
        delete_value(NAME).unwrap();
        assert_eq!(read_value(NAME).unwrap(), None);
        // removing a missing value is not an error
        delete_value(NAME).unwrap();
    }
}
