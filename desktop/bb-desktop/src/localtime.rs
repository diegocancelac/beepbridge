//! Local time with offset for the scan log (SPEC §10.3). The standard library only knows
//! UTC and a time crate would be one more dependency, so the offset is asked to the system.

use std::sync::Arc;

use bb_core::time::rfc3339_utc;

/// Minutes east of UTC at the given Unix milliseconds. Tests give a fixed one.
pub type Offset = Arc<dyn Fn(i64) -> i32 + Send + Sync>;

/// The offset of the system's time zone, with its daylight saving rules.
pub fn system() -> Offset {
    Arc::new(system_offset)
}

/// `unix_ms` as RFC 3339 in the zone `offset`, e.g. `2026-12-15T10:20:30.123+01:00`.
pub fn rfc3339_local(unix_ms: i64, offset: &Offset) -> String {
    let minutes = offset(unix_ms);
    let shifted = rfc3339_utc(unix_ms + i64::from(minutes) * 60_000);
    let sign = if minutes < 0 { '-' } else { '+' };
    let m = minutes.unsigned_abs();
    format!(
        "{}{sign}{:02}:{:02}",
        shifted.trim_end_matches('Z'),
        m / 60,
        m % 60
    )
}

#[cfg(unix)]
fn system_offset(unix_ms: i64) -> i32 {
    let secs = unix_ms.div_euclid(1000) as libc::time_t;
    // SAFETY: `tm` is plain data that `localtime_r` fills; both pointers are valid for the
    // call, and it keeps neither.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&secs, &mut tm).is_null() {
            return 0;
        }
        (tm.tm_gmtoff / 60) as i32
    }
}

#[cfg(windows)]
fn system_offset(unix_ms: i64) -> i32 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    };
    // FILETIME counts 100 ns from 1601-01-01.
    const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
    const PER_MS: i64 = 10_000;
    const PER_MINUTE: i64 = 600_000_000;
    let ticks = unix_ms.div_euclid(1000) * 1000 * PER_MS + UNIX_EPOCH;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: the structures are plain data owned by this frame; a null time zone means the
    // current one.
    unsafe {
        let mut utc_time: SYSTEMTIME = std::mem::zeroed();
        let mut local_time: SYSTEMTIME = std::mem::zeroed();
        let mut local: FILETIME = std::mem::zeroed();
        if FileTimeToSystemTime(&utc, &mut utc_time) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc_time, &mut local_time) == 0
            || SystemTimeToFileTime(&local_time, &mut local) == 0
        {
            return 0;
        }
        let shifted = (i64::from(local.dwHighDateTime) << 32) | i64::from(local.dwLowDateTime);
        ((shifted - ticks) / PER_MINUTE) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::time::parse_rfc3339;

    #[test]
    fn the_offset_is_written_and_the_instant_is_kept() {
        let ms = 1_797_326_430_123;
        for (minutes, text) in [
            (60, "2026-12-15T10:20:30.123+01:00"),
            (0, "2026-12-15T09:20:30.123+00:00"),
            (-210, "2026-12-15T05:50:30.123-03:30"),
        ] {
            let offset: Offset = Arc::new(move |_| minutes);
            let s = rfc3339_local(ms, &offset);
            assert_eq!(s, text);
            assert_eq!(parse_rfc3339(&s), Some(ms));
        }
    }

    #[test]
    fn the_system_gives_an_offset_that_exists() {
        let minutes = system()(1_797_326_430_000);
        assert!((-14 * 60..=14 * 60).contains(&minutes), "{minutes}");
    }
}
