use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

pub fn user_home_directory() -> Option<PathBuf> {
    select_user_home(env::var_os("HOME"), env::var_os("USERPROFILE"))
}

fn select_user_home(home: Option<OsString>, user_profile: Option<OsString>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        user_profile
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                home.filter(|value| !value.is_empty())
                    .map(normalize_windows_home)
            })
    }

    #[cfg(not(windows))]
    {
        home.filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                user_profile
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
    }
}

#[cfg(windows)]
fn normalize_windows_home(home: OsString) -> PathBuf {
    let value = home.to_string_lossy();
    let bytes = value.as_bytes();

    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b'/' {
        let drive = (bytes[1] as char).to_ascii_uppercase();
        let remainder = value[3..].replace('/', "\\");
        return PathBuf::from(format!("{}:\\{}", drive, remainder));
    }

    PathBuf::from(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_prefers_user_profile_over_msys_home() {
        assert_eq!(
            select_user_home(
                Some(OsString::from("/c/Users/kryon")),
                Some(OsString::from(r"C:\Users\kryon")),
            ),
            Some(PathBuf::from(r"C:\Users\kryon"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_normalizes_msys_home_when_user_profile_is_missing() {
        assert_eq!(
            select_user_home(Some(OsString::from("/c/Users/kryon")), None),
            Some(PathBuf::from(r"C:\Users\kryon"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_prefers_home() {
        assert_eq!(
            select_user_home(
                Some(OsString::from("/home/kryon")),
                Some(OsString::from("/ignored")),
            ),
            Some(PathBuf::from("/home/kryon"))
        );
    }
}
