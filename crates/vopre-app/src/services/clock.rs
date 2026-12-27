//! What time it is, and the time zone of this computer, which the standard library doesn't know.

use std::time::{SystemTime, UNIX_EPOCH};

/// In Unix seconds.
pub fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

/// How far the local time is ahead of UTC at `time` (Unix seconds), in seconds. It isn't the same
/// all year where there is daylight saving. 0 if the system doesn't say.
pub fn utc_offset(time: i64) -> i64 {
    local_offset(time).unwrap_or(0)
}

#[cfg(target_os = "windows")]
fn local_offset(time: i64) -> Option<i64> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};

    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(file: *const FILETIME, system: *mut SYSTEMTIME) -> i32;
        fn SystemTimeToFileTime(system: *const SYSTEMTIME, file: *mut FILETIME) -> i32;
        // Without a zone it takes the one of the system.
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const core::ffi::c_void,
            utc: *const SYSTEMTIME,
            local: *mut SYSTEMTIME,
        ) -> i32;
    }

    /// From 1601, where file times start, to 1970.
    const TO_1970: i64 = 11_644_473_600;
    const PER_SECOND: i64 = 10_000_000;
    let ticks = u64::try_from(time.checked_add(TO_1970)?.checked_mul(PER_SECOND)?).ok()?;
    let mut file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: plain numbers, for which all zeros is a value.
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is to a whole value of its type that outlives the calls, or null where
    // that is allowed.
    let done = unsafe {
        FileTimeToSystemTime(&raw const file, &raw mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &raw const utc, &raw mut local)
                != 0
            && SystemTimeToFileTime(&raw const local, &raw mut file) != 0
    };
    let local = i64::from(file.dwHighDateTime) << 32 | i64::from(file.dwLowDateTime);
    done.then_some(local / PER_SECOND - TO_1970 - time)
}

#[cfg(not(target_os = "windows"))]
fn local_offset(time: i64) -> Option<i64> {
    use std::ffi::{c_char, c_int, c_long};

    /// `struct tm`, the same on Linux and macOS.
    #[repr(C)]
    struct Local {
        /// Seconds, minutes, hours, day, month, year, day of the week and of the year, summer time.
        fields: [c_int; 9],
        utc_offset: c_long,
        zone: *const c_char,
    }
    // In the C library, which the standard library links.
    unsafe extern "C" {
        fn localtime_r(time: *const i64, local: *mut Local) -> *mut Local;
    }
    let mut local = Local {
        fields: [0; 9],
        utc_offset: 0,
        zone: std::ptr::null(),
    };
    // SAFETY: both point to whole values that outlive the call.
    let done = unsafe { localtime_r(&raw const time, &raw mut local) };
    (!done.is_null()).then_some(local.utc_offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_is_one_that_a_time_zone_can_have() {
        const HOUR: i64 = 60 * 60;
        // In winter and in summer, now, and at the very start.
        for time in [1_768_435_200, 1_784_073_600, now(), 0] {
            let offset = local_offset(time).expect("the system knows its time zone");
            assert!((-12 * HOUR..=14 * HOUR).contains(&offset), "{offset}");
            assert_eq!(offset % (15 * 60), 0, "{offset}");
        }
        assert!(now() > 1_700_000_000);
    }
}
