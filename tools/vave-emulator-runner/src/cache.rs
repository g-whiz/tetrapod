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

/// What a set needs besides its lines.
#[derive(Clone, Copy, Debug, Default)]
struct Set {
    /// How many lines it holds.
    count: usize,
    /// A bit for each node of the tree, of which there are at most 31, from bit 1 on.
    tree: u32,
}

/// A cache that is empty at first and only counts what it lacks.
#[derive(Clone, Debug)]
pub(crate) struct Cache {
    shape: CacheShape,
    /// The power of two that is the size of a line, if it is one.
    line_bits: Option<u32>,
    sets: Vec<Set>,
    /// The places of all sets, one set after the other. For the rules of age, the line of a set
    /// that gives way comes first.
    lines: Vec<u32>,
    random: u32,
}

impl Cache {
    pub(crate) fn new(shape: CacheShape) -> Self {
        let sets = vec![Set::default(); shape.sets as usize];
        Self {
            shape,
            line_bits: shape.line.is_power_of_two().then(|| shape.line.ilog2()),
            lines: vec![0; sets.len() * shape.ways],
            sets,
            random: 1,
        }
    }

    /// Returns the numbers of the lines that hold the bytes from `first` to `last`.
    #[inline]
    pub(crate) const fn lines(&self, first: u32, last: u32) -> RangeInclusive<u32> {
        if let Some(bits) = self.line_bits {
            return first >> bits..=last >> bits;
        }
        let size = self.shape.line;
        first / size..=last / size
    }

    /// Returns whether the cache holds a line, and loads it if not.
    ///
    /// Except with a tree, another use of the line that was used or loaded last changes nothing.
    #[inline]
    pub(crate) fn finds(&mut self, line: u32) -> bool {
        let CacheShape {
            sets,
            ways,
            replacement,
            ..
        } = self.shape;
        let number = if sets.is_power_of_two() {
            line & (sets - 1)
        } else {
            line % sets
        } as usize;
        let set = &mut self.sets[number];
        let places = &mut self.lines[number * ways..][..ways];
        if replacement != Replacement::TreePlru && set.count > 0 && places[set.count - 1] == line {
            return true;
        }
        let found = places[..set.count].iter().position(|held| *held == line);
        match (replacement, found) {
            (Replacement::Lru, Some(way)) => places[way..set.count].rotate_left(1),
            (Replacement::TreePlru, Some(way)) => set.point_away(way, ways),
            (_, Some(_)) => {}
            (_, None) if set.count < ways => {
                places[set.count] = line;
                if replacement == Replacement::TreePlru {
                    set.point_away(set.count, ways);
                }
                set.count += 1;
            }
            (Replacement::Lru | Replacement::Fifo, None) => {
                places.rotate_left(1);
                places[ways - 1] = line;
            }
            (Replacement::TreePlru, None) => {
                let way = set.pointed(ways);
                places[way] = line;
                set.point_away(way, ways);
            }
            (Replacement::Random, None) => {
                self.random ^= self.random << 13;
                self.random ^= self.random >> 17;
                self.random ^= self.random << 5;
                places[usize::try_from(self.random >> 8).unwrap_or(0) % ways] = line;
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
    fn a_repeated_use_changes_only_a_tree() {
        let lines = [0, 1, 2, 3, 0, 3, 4, 1];
        let found = misses(Replacement::TreePlru, &lines);
        assert_eq!(found, [1, 1, 1, 1, 0, 0, 1, 1]);
        for replacement in [Replacement::Lru, Replacement::Fifo] {
            let found = misses(replacement, &[0, 1, 2, 3, 3, 3, 4, 1, 0]);
            assert_eq!(found, [1, 1, 1, 1, 0, 0, 1, 0, 1], "{replacement:?}");
        }
    }

    #[test]
    fn a_line_that_is_used_again_stays_in_a_set_with_free_places() {
        let found = misses(Replacement::Lru, &[1, 2, 1, 3, 4, 5, 1, 2]);
        assert_eq!(found, [1, 1, 0, 1, 1, 1, 0, 1]);
    }

    #[test]
    fn the_number_of_sets_need_not_be_a_power_of_two() {
        let mut cache = Cache::new("3:1:64:lru".parse().unwrap());
        let mut misses = |line: u32| cache.access(line * 64, line * 64);
        assert_eq!([0, 16, 32, 0].map(&mut misses), [1, 1, 1, 0]);
        assert_eq!([48, 0, 16].map(&mut misses), [1, 1, 0]);
    }

    #[test]
    fn the_size_of_a_line_decides_which_bytes_belong_to_it() {
        for (shape, size) in [("4:1:32:lru", 32), ("3:1:48:lru", 48)] {
            let cache = Cache::new(shape.parse().unwrap());
            assert_eq!(cache.lines(size - 1, 2 * size), 0..=2, "{shape}");
        }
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
