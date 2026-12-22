use crate::sys::pal::abi;
use crate::time::Duration;

const NANOS_PER_SEC: u64 = 1_000_000_000;

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Timespec {
    secs: i64,
    nanos: u32,
}

impl Timespec {
    const ZERO: Timespec = Timespec { secs: 0, nanos: 0 };

    fn now(clock: i32) -> Timespec {
        let mut secs: i64 = 0;
        let mut nanos: i64 = 0;
        let rc = unsafe { abi::__silica_sys_clock_get(clock, &mut secs, &mut nanos) };
        assert_eq!(rc, 0, "clock_get failed on Silica");
        Timespec { secs, nanos: nanos as u32 }
    }

    pub(crate) fn from_nanos_u64(ns: u64) -> Timespec {
        Timespec { secs: (ns / NANOS_PER_SEC) as i64, nanos: (ns % NANOS_PER_SEC) as u32 }
    }

    fn sub_timespec(&self, other: &Timespec) -> Result<Duration, Duration> {
        if self >= other {
            let (secs, nanos) = if self.nanos >= other.nanos {
                (self.secs.wrapping_sub(other.secs) as u64, self.nanos - other.nanos)
            } else {
                (
                    self.secs.wrapping_sub(other.secs).wrapping_sub(1) as u64,
                    self.nanos + (NANOS_PER_SEC as u32) - other.nanos,
                )
            };
            Ok(Duration::new(secs, nanos))
        } else {
            match other.sub_timespec(self) {
                Ok(d) => Err(d),
                Err(d) => Ok(d),
            }
        }
    }

    fn checked_add_duration(&self, other: &Duration) -> Option<Timespec> {
        let mut secs = self.secs.checked_add(i64::try_from(other.as_secs()).ok()?)?;
        let mut nanos = self.nanos + other.subsec_nanos();
        if nanos >= NANOS_PER_SEC as u32 {
            nanos -= NANOS_PER_SEC as u32;
            secs = secs.checked_add(1)?;
        }
        Some(Timespec { secs, nanos })
    }

    fn checked_sub_duration(&self, other: &Duration) -> Option<Timespec> {
        let mut secs = self.secs.checked_sub(i64::try_from(other.as_secs()).ok()?)?;
        let nanos = if self.nanos >= other.subsec_nanos() {
            self.nanos - other.subsec_nanos()
        } else {
            secs = secs.checked_sub(1)?;
            self.nanos + (NANOS_PER_SEC as u32) - other.subsec_nanos()
        };
        Some(Timespec { secs, nanos })
    }
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Instant {
    t: Timespec,
}

impl Instant {
    pub fn now() -> Instant {
        Instant { t: Timespec::now(abi::CLOCK_MONOTONIC) }
    }

    pub fn checked_sub_instant(&self, other: &Instant) -> Option<Duration> {
        self.t.sub_timespec(&other.t).ok()
    }

    pub fn checked_add_duration(&self, other: &Duration) -> Option<Instant> {
        Some(Instant { t: self.t.checked_add_duration(other)? })
    }

    pub fn checked_sub_duration(&self, other: &Duration) -> Option<Instant> {
        Some(Instant { t: self.t.checked_sub_duration(other)? })
    }
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SystemTime {
    t: Timespec,
}

pub const UNIX_EPOCH: SystemTime = SystemTime { t: Timespec::ZERO };

impl SystemTime {
    pub const MAX: SystemTime =
        SystemTime { t: Timespec { secs: i64::MAX, nanos: (NANOS_PER_SEC as u32) - 1 } };

    pub const MIN: SystemTime = SystemTime { t: Timespec { secs: i64::MIN, nanos: 0 } };

    pub(crate) fn from_nanos(ns: u64) -> SystemTime {
        SystemTime { t: Timespec::from_nanos_u64(ns) }
    }

    pub fn now() -> SystemTime {
        SystemTime { t: Timespec::now(abi::CLOCK_REALTIME) }
    }

    pub fn sub_time(&self, other: &SystemTime) -> Result<Duration, Duration> {
        self.t.sub_timespec(&other.t)
    }

    pub fn checked_add_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime { t: self.t.checked_add_duration(other)? })
    }

    pub fn checked_sub_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime { t: self.t.checked_sub_duration(other)? })
    }
}
