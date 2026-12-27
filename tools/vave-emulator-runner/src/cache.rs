//! Models of the caches between the processor and the flash.

use core::{ops::RangeInclusive, str::FromStr};

/// Which line of a full set gives way to a new one.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new rule has to reach every match on it"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// The line that was used the longest time ago.
    LeastRecent,
    /// The line that a tree of one bit for each pair of halves points to.
    Tree,
    /// The line that was loaded the longest time ago.
    Oldest,
    /// Any line, by a fixed sequence of random numbers.
    Random,
}

/// The size and the rule of a cache.
///
/// ```
/// use vave_emulator_runner::{CacheShape, Replacement};
///
/// let shape: CacheShape = "32:8:64:random".parse()?;
/// assert_eq!(shape, CacheShape::new(32, 8, 64, Replacement::Random)?);
/// assert!("32:7:64:random".parse::<CacheShape>().is_err());
/// # Ok::<(), String>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheShape {
    sets: u32,
    ways: usize,
    line: u32,
    replacement: Replacement,
}

impl CacheShape {
    /// Creates the shape of a cache of `kibibytes` with lines of `line` bytes.
    ///
    /// # Errors
    ///
    /// Returns a description if the lines do not fill whole sets, or if the tree has no
    /// power of two as its number of ways.
    pub fn new(
        kibibytes: u32,
        ways: u32,
        line: u32,
        replacement: Replacement,
    ) -> Result<Self, String> {
        let bytes = kibibytes * 1024;
        let sets = line
            .checked_mul(ways)
            .and_then(|set| bytes.checked_div(set))
            .unwrap_or(0);
        let is_even = replacement != Replacement::Tree || ways.is_power_of_two();
        if sets == 0 || sets * ways * line != bytes || !is_even {
            return Err(format!(
                "no cache of {kibibytes} KiB has {ways} ways with lines of {line} bytes"
            ));
        }
        Ok(Self {
            sets,
            ways: usize::try_from(ways).map_err(|error| error.to_string())?,
            line,
            replacement,
        })
    }
}

impl FromStr for CacheShape {
    type Err = String;

    /// Reads the size in KiB, the number of ways, the bytes of a line, and `lru`, `tree`,
    /// `fifo`, or `random`, with colons between them.
    fn from_str(text: &str) -> Result<Self, String> {
        let fields: Vec<&str> = text.split(':').collect();
        let [size, ways, line, rule] = fields.as_slice() else {
            return Err(format!("expected SIZE:WAYS:LINE:RULE, found {text}"));
        };
        let number = |field: &str| field.parse::<u32>().map_err(|error| error.to_string());
        let replacement = match *rule {
            "lru" => Replacement::LeastRecent,
            "tree" => Replacement::Tree,
            "fifo" => Replacement::Oldest,
            "random" => Replacement::Random,
            other => return Err(format!("no rule has the name {other}")),
        };
        Self::new(number(size)?, number(ways)?, number(line)?, replacement)
    }
}

/// The lines of a set, whose order gives the one that gives way next.
#[derive(Clone, Debug, Default)]
struct Set {
    /// For the rules of age, the line that gives way comes first.
    lines: Vec<u32>,
    tree: u32,
}

/// A cache that is empty at first and only counts what it lacks.
#[derive(Clone, Debug)]
pub(crate) struct Cache {
    shape: CacheShape,
    sets: Vec<Set>,
    random: u32,
}

impl Cache {
    pub(crate) fn new(shape: CacheShape) -> Self {
        Self {
            shape,
            sets: (0..shape.sets).map(|_| Set::default()).collect(),
            random: 1,
        }
    }

    /// Returns the numbers of the lines that hold the bytes from `first` to `last`.
    pub(crate) const fn lines(&self, first: u32, last: u32) -> RangeInclusive<u32> {
        let size = self.shape.line;
        first / size..=last / size
    }

    /// Returns whether the cache holds a line, and loads it if not.
    pub(crate) fn finds(&mut self, line: u32) -> bool {
        let CacheShape {
            sets,
            ways,
            replacement,
            ..
        } = self.shape;
        let place = line
            .checked_rem(sets)
            .and_then(|set| usize::try_from(set).ok());
        let Some(set) = place.and_then(|set| self.sets.get_mut(set)) else {
            return false;
        };
        let found = set.lines.iter().position(|held| *held == line);
        match (replacement, found) {
            (Replacement::LeastRecent, Some(way)) => {
                set.lines.remove(way);
                set.lines.push(line);
            }
            (Replacement::Tree, Some(way)) => set.point_away(way, ways),
            (_, Some(_)) => {}
            (Replacement::LeastRecent | Replacement::Oldest, None) => {
                if set.lines.len() == ways {
                    set.lines.remove(0);
                }
                set.lines.push(line);
            }
            (Replacement::Tree | Replacement::Random, None) => {
                let mut way = set.lines.len();
                if way < ways {
                    set.lines.push(line);
                } else {
                    way = if replacement == Replacement::Tree {
                        set.pointed(ways)
                    } else {
                        self.random ^= self.random << 13;
                        self.random ^= self.random >> 17;
                        self.random ^= self.random << 5;
                        usize::try_from(self.random >> 8).unwrap_or(0) % ways
                    };
                    set.lines[way] = line;
                }
                if replacement == Replacement::Tree {
                    set.point_away(way, ways);
                }
            }
        }
        found.is_some()
    }
}

impl Set {
    /// Lets each bit on the path to `way` point to the other half.
    fn point_away(&mut self, way: usize, ways: usize) {
        let mut node = 1;
        for level in (0..ways.ilog2()).rev() {
            let half = way >> level & 1;
            if half == 0 {
                self.tree |= 1 << node;
            } else {
                self.tree &= !(1 << node);
            }
            node = 2 * node + half;
        }
    }

    fn pointed(&self, ways: usize) -> usize {
        let mut node = 1;
        while node < ways {
            node = 2 * node + usize::from(self.tree >> node & 1 != 0);
        }
        node - ways
    }
}

#[cfg(test)]
mod tests {
    use super::{Cache, CacheShape, Replacement};

    impl Cache {
        /// Uses the bytes from `first` to `last`, and returns how many lines were missing.
        fn access(&mut self, first: u32, last: u32) -> usize {
            let lines = self.lines(first, last);
            lines.filter(|line| !self.finds(*line)).count()
        }
    }

    /// Returns the misses of each line in a cache with one set of 4 ways.
    fn misses(replacement: Replacement, lines: &[u32]) -> Vec<usize> {
        let mut cache = Cache::new(CacheShape::new(1, 4, 256, replacement).unwrap());
        let mut touch = |line: &u32| cache.access(line * 256, line * 256 + 3);
        lines.iter().map(&mut touch).collect()
    }

    #[test]
    fn each_rule_replaces_its_own_line() {
        let lines = [0, 1, 2, 3, 0, 4, 0, 1, 2];
        let found = |replacement| misses(replacement, &lines);
        assert_eq!(found(Replacement::LeastRecent), [1, 1, 1, 1, 0, 1, 0, 1, 1]);
        assert_eq!(found(Replacement::Oldest), [1, 1, 1, 1, 0, 1, 1, 1, 1]);
        assert_eq!(found(Replacement::Tree), [1, 1, 1, 1, 0, 1, 0, 0, 1]);
        assert_eq!(found(Replacement::Random)[..6], [1, 1, 1, 1, 0, 1]);
    }

    #[test]
    fn a_loop_that_is_too_large_misses_less_with_random_places() {
        let lines: Vec<u32> = (0..500).map(|number| number % 5).collect();
        let sum = |replacement| misses(replacement, &lines).iter().sum::<usize>();
        assert_eq!(sum(Replacement::LeastRecent), 500);
        assert!((150..350).contains(&sum(Replacement::Random)));
    }

    #[test]
    fn an_access_over_the_end_of_a_line_uses_both() {
        let mut cache = Cache::new("4:1:32:lru".parse().unwrap());
        assert_eq!(cache.access(30, 33), 2);
        assert_eq!(cache.access(0, 63), 0);
        assert_eq!(cache.access(4096, 4097), 1);
        assert_eq!(cache.access(0, 1), 1);
    }
}
