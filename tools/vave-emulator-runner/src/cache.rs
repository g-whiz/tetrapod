//! Models of the caches between the processor and the flash.

use core::{ops::RangeInclusive, str::FromStr};

/// Which line of a full set gives way to a new one.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new rule has to reach every match on it"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// The least recently used line.
    Lru,
    /// The line to which a tree points that has a bit for each pair of halves, as an estimate
    /// of [`Lru`](Self::Lru).
    TreePlru,
    /// First in, first out: the line that was loaded the longest time ago.
    Fifo,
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
    /// Returns a description if the lines do not fill whole sets, or if a cache with a tree
    /// has a number of ways that is no power of two or is above 32.
    pub fn new(
        kibibytes: u32,
        ways: u32,
        line: u32,
        replacement: Replacement,
    ) -> Result<Self, String> {
        let has_tree = ways.is_power_of_two() && ways <= u32::BITS;
        let sets = kibibytes
            .checked_mul(1024)
            .zip(line.checked_mul(ways))
            .filter(|(bytes, set)| *bytes > 0 && bytes.checked_rem(*set) == Some(0))
            .filter(|_| replacement != Replacement::TreePlru || has_tree)
            .and_then(|(bytes, set)| bytes.checked_div(set))
            .ok_or_else(|| {
                format!("no cache of {kibibytes} KiB has {ways} ways with lines of {line} bytes and this rule")
            })?;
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
            "lru" => Replacement::Lru,
            "tree" => Replacement::TreePlru,
            "fifo" => Replacement::Fifo,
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
    /// A bit for each node of the tree, of which there are at most 31, from bit 1 on.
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
            (Replacement::Lru, Some(way)) => {
                set.lines.remove(way);
                set.lines.push(line);
            }
            (Replacement::TreePlru, Some(way)) => set.point_away(way, ways),
            (_, Some(_)) => {}
            (Replacement::Lru | Replacement::Fifo, None) => {
                if set.lines.len() == ways {
                    set.lines.remove(0);
                }
                set.lines.push(line);
            }
            (Replacement::TreePlru | Replacement::Random, None) => {
                let mut way = set.lines.len();
                if way < ways {
                    set.lines.push(line);
                } else {
                    way = if replacement == Replacement::TreePlru {
                        set.pointed(ways)
                    } else {
                        self.random ^= self.random << 13;
                        self.random ^= self.random >> 17;
                        self.random ^= self.random << 5;
                        usize::try_from(self.random >> 8).unwrap_or(0) % ways
                    };
                    set.lines[way] = line;
                }
                if replacement == Replacement::TreePlru {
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
        assert_eq!(found(Replacement::Lru), [1, 1, 1, 1, 0, 1, 0, 1, 1]);
        assert_eq!(found(Replacement::Fifo), [1, 1, 1, 1, 0, 1, 1, 1, 1]);
        assert_eq!(found(Replacement::TreePlru), [1, 1, 1, 1, 0, 1, 0, 0, 1]);
        assert_eq!(found(Replacement::Random)[..6], [1, 1, 1, 1, 0, 1]);
    }

    #[test]
    fn only_a_tree_needs_a_power_of_two_up_to_32_as_the_number_of_ways() {
        let is_accepted = |shape: &str| shape.parse::<CacheShape>().is_ok();
        for shape in ["48:6:64:lru", "32:64:64:lru", "32:32:64:tree"] {
            assert!(is_accepted(shape), "{shape}");
        }
        for shape in ["48:6:64:tree", "32:64:64:tree", "0:8:64:lru", "32:0:64:lru"] {
            assert!(!is_accepted(shape), "{shape}");
        }
        assert!(!is_accepted("4194304:8:64:lru"));
    }

    #[test]
    fn a_tree_of_32_ways_keeps_every_line_of_a_full_set() {
        let mut cache = Cache::new("8:32:256:tree".parse().unwrap());
        let mut sum = || {
            (0..32)
                .map(|line| cache.access(line * 256, line * 256))
                .sum::<usize>()
        };
        assert_eq!([sum(), sum()], [32, 0]);
    }

    #[test]
    fn a_loop_that_is_too_large_misses_less_with_random_places() {
        let lines: Vec<u32> = (0..500).map(|number| number % 5).collect();
        let sum = |replacement| misses(replacement, &lines).iter().sum::<usize>();
        assert_eq!(sum(Replacement::Lru), 500);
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
