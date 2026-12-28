//! Picks the weather by the clock, with the same rule as the game.

use std::time::Duration;

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;
/// Is after how many years the calendar repeats.
const CYCLE: i32 = 400;
/// Is how many days such a cycle has.
const DAYS_PER_CYCLE: u64 = 146_097;
const FIRST_YEAR: i32 = 1970;
/// Keeps the numbers of days in different years apart.
const DAYS_PER_YEAR: i32 = 400;
/// Is the first number of the hash that the game uses, which is called FNV.
const HASH_START: i32 = -2_128_831_035;
const HASH_FACTOR: i32 = 16_777_619;
/// Spread a hash over all bits.
const SPREAD: [i32; 2] = [2_146_121_005, -2_073_254_261];
/// Are the bits of a hash that become a number from 0 to 1.
const UNIT_BITS: u32 = 24;

/// Says how often the weather changes, and how likely each one is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clock {
    interval: Duration,
    /// Has a number for each weather, which don't have to add up to 1.
    chances: Vec<f32>,
}

impl Clock {
    /// Creates the clock of a map, unless its interval has no length or is longer than a day.
    pub(super) fn new(minutes: f32, chances: Vec<f32>) -> Option<Self> {
        let interval = Duration::try_from_secs_f32(minutes * 60.0).ok()?;
        let is_usable = interval >= Duration::from_secs(1)
            && interval <= Duration::from_secs(SECONDS_PER_DAY)
            && !chances.is_empty();
        is_usable.then_some(Clock { interval, chances })
    }

    /// Returns the numbers of the weather before and now, and for how long it is the current one.
    pub(super) fn at(&self, since_epoch: Duration) -> (usize, usize, Duration) {
        let days = since_epoch.as_secs() / SECONDS_PER_DAY;
        let today = since_epoch - Duration::from_secs(days * SECONDS_PER_DAY);
        let number = (today.as_nanos() / self.interval.as_nanos()) as i32;
        let since = Duration::from_nanos((today.as_nanos() % self.interval.as_nanos()) as u64);
        let day = numbered(days);
        (self.pick(day, number - 1), self.pick(day, number), since)
    }

    /// Returns the weather of an interval, which can be on the day before or after.
    fn pick(&self, day: i32, number: i32) -> usize {
        let per_day = (SECONDS_PER_DAY as f32 / self.interval.as_secs_f32()) as i32;
        let day = day.wrapping_add(number.div_euclid(per_day));
        // The game means to use the weather before as well, but it always passes 0.
        let hash = hash([day, number.rem_euclid(per_day), 0]);
        let mut left = unit(hash) * self.chances.iter().sum::<f32>();
        let picked = self.chances.iter().position(|chance| {
            left -= chance;
            left <= 0.0
        });
        picked.unwrap_or(self.chances.len() - 1)
    }
}

/// Returns the number that the game gives to a day, from the days since 1970.
fn numbered(days: u64) -> i32 {
    let cycles = (days / DAYS_PER_CYCLE) as i32;
    let mut year = cycles.wrapping_mul(CYCLE).wrapping_add(FIRST_YEAR);
    let mut day = (days % DAYS_PER_CYCLE) as i32;
    loop {
        let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let length = 365 + i32::from(is_leap);
        if day < length {
            return year.wrapping_mul(DAYS_PER_YEAR).wrapping_add(day + 1);
        }
        day -= length;
        year = year.wrapping_add(1);
    }
}

fn hash(numbers: [i32; 3]) -> i32 {
    let add = |hash: i32, number: i32| (hash ^ number).wrapping_mul(HASH_FACTOR);
    numbers.into_iter().fold(HASH_START, add)
}

/// Returns a number from 0 to 1 that looks random.
fn unit(hash: i32) -> f32 {
    let spread = |hash: i32, bits: u32| hash ^ (hash.cast_unsigned() >> bits).cast_signed();
    let hash = spread(hash, 16).wrapping_mul(SPREAD[0]);
    let hash = spread(hash, 15).wrapping_mul(SPREAD[1]);
    let bits = spread(hash, 16) & ((1 << UNIT_BITS) - 1);
    bits as f32 / (1 << UNIT_BITS) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: usize = 0;
    const RAIN: usize = 1;
    const FOG: usize = 2;
    /// Is when 2026-12-25 started in UTC.
    const CHRISTMAS: u64 = 1_798_156_800;

    fn clock() -> Clock {
        Clock::new(10.0, vec![0.7, 0.2, 0.1]).unwrap()
    }

    #[test]
    fn the_weather_is_what_the_game_logged() {
        let known = [
            (10, 20, RAIN),
            (10, 30, CLEAR),
            (18, 50, FOG),
            (19, 0, RAIN),
            (19, 30, FOG),
            (19, 50, RAIN),
            (20, 0, CLEAR),
            (20, 30, FOG),
            (20, 40, CLEAR),
            (21, 20, RAIN),
            (21, 30, CLEAR),
            (21, 40, RAIN),
            (21, 50, CLEAR),
            (22, 0, RAIN),
            (22, 10, CLEAR),
            (23, 0, RAIN),
            (23, 30, FOG),
            (23, 40, CLEAR),
        ];
        for (hour, minute, expected) in known {
            let time = CHRISTMAS + hour * 3600 + minute * 60;
            let (before, now, since) = clock().at(Duration::from_secs(time + 7));
            assert_eq!(now, expected, "{hour}:{minute}");
            assert_ne!(before, now, "{hour}:{minute}");
            assert_eq!(since, Duration::from_secs(7));
        }
    }

    #[test]
    fn midnight_knows_the_day_before() {
        let midnight = Duration::from_secs(CHRISTMAS);
        let (_, last, _) = clock().at(midnight - Duration::from_secs(1));
        assert_eq!(clock().at(midnight).0, last);
    }

    #[test]
    fn days_are_counted_from_each_new_year() {
        assert_eq!(numbered(0), 1970 * 400 + 1);
        assert_eq!(numbered(CHRISTMAS / SECONDS_PER_DAY), 2026 * 400 + 359);
        // The last day of 2000 is the 366th.
        assert_eq!(numbered(11_322), 2000 * 400 + 366);
        assert_eq!(numbered(11_323), 2001 * 400 + 1);
    }

    #[test]
    fn any_time_has_a_weather() {
        clock().at(Duration::from_millis(u64::MAX));
        let odd = Clock::new(1000.0, vec![0.0]).unwrap();
        assert_eq!(odd.at(Duration::from_secs(CHRISTMAS - 1)).1, 0);
        for minutes in [0.0, -1.0, f32::NAN, f32::INFINITY, 2000.0] {
            assert_eq!(Clock::new(minutes, vec![1.0]), None);
        }
        assert_eq!(Clock::new(10.0, Vec::new()), None);
    }
}
