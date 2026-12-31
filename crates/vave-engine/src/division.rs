use vave_seq::TRACKS;

use crate::overload::{Cycles, costs};

/// Which of two cores renders each part of a block.
///
/// The first core has the events and the mixer. It always adds the tracks, runs the delay, and
/// writes the output. The tracks and the reverb run on either core. The choice changes the time
/// of a block and no bit of its sound.
///
/// # Examples
///
/// ```
/// use vave_engine::{BlockCosts, Division, ReverbPlace, overload::Cycles};
///
/// // One track that costs as much as the other three together.
/// let costs = BlockCosts::of_tracks([300_000, 100_000, 100_000, 100_000].map(Cycles::new));
/// let best = Division::best(&costs);
/// assert_eq!(best.are_second(), [true, false, false, false]);
/// assert_eq!(best.reverb(), ReverbPlace::SecondBesideSum);
/// assert!(best.end(&costs) < Division::FIXED.end(&costs));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Division {
    are_second: [bool; TRACKS],
    reverb: ReverbPlace,
}

/// Where the reverb of a block runs.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller has to run the reverb in each of these places"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbPlace {
    /// On the first core, after its tracks.
    First,
    /// On the second core, after its tracks.
    Second,
    /// On the second core, while the first one adds the tracks and runs the delay.
    SecondBesideSum,
}

impl ReverbPlace {
    /// Every place.
    pub const ALL: [Self; 3] = [Self::First, Self::Second, Self::SecondBesideSum];
}

/// What the parts of a block cost, for [`Division::best`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller that knows the costs better sets each of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockCosts {
    /// Each track.
    pub tracks: [Cycles; TRACKS],
    /// The reverb.
    pub reverb: Cycles,
    /// The sum of the tracks and the delay.
    pub sum_and_delay: Cycles,
}

impl BlockCosts {
    /// Takes the costs of the tracks, and those of the mixer from the table of [`costs`].
    #[must_use]
    pub const fn of_tracks(tracks: [Cycles; TRACKS]) -> Self {
        Self {
            tracks,
            reverb: costs::REVERB,
            sum_and_delay: costs::SUM_AND_DELAY,
        }
    }
}

/// What both cores run of a block before its sum, from [`Division::share`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller has to run the part of each core"
)]
#[derive(Debug)]
pub struct CoreParts<T, R> {
    /// The part of the first core.
    pub first: CorePart<T, R>,
    /// The part of the second core, or `None` if it has nothing to do.
    pub second: Option<CorePart<T, R>>,
}

/// What one core runs of a block before its sum: some tracks, and then the reverb if it is here.
#[expect(clippy::exhaustive_structs, reason = "a caller has to run both parts")]
#[derive(Debug)]
pub struct CorePart<T, R> {
    /// Each track at the place of its number.
    pub tracks: [Option<T>; TRACKS],
    /// The reverb.
    pub reverb: Option<R>,
}

impl Division {
    /// The first two tracks on the first core, and the others and then the reverb on the second
    /// one.
    pub const FIXED: Self = Self::new([false, false, true, true], ReverbPlace::Second);

    /// The number of divisions.
    pub const COUNT: u8 = 48;

    /// Creates a division from the tracks that the second core renders, and the place of the
    /// reverb.
    #[must_use]
    pub const fn new(are_second: [bool; TRACKS], reverb: ReverbPlace) -> Self {
        Self { are_second, reverb }
    }

    /// Returns the division with this number, counted from 0, or `None` after the last one.
    ///
    /// The lowest 4 bits stand for the tracks, and a set one means the second core. The rest is
    /// the place of the reverb in the order of [`ReverbPlace::ALL`].
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        let reverb = ReverbPlace::ALL.get(usize::from(number / 16))?;
        let are_second = core::array::from_fn(|track| number >> track & 1 == 1);
        Some(Self::new(are_second, *reverb))
    }

    /// Returns the number that [`from_number`](Self::from_number) turns into this division.
    #[must_use]
    pub fn number(self) -> u8 {
        let tracks = (0..).zip(self.are_second);
        tracks.fold(16 * self.reverb as u8, |number, (track, is_second)| {
            number | u8::from(is_second) << track
        })
    }

    /// Returns the division whose block ends first by `costs`.
    ///
    /// Among equal ones, [`FIXED`](Self::FIXED) comes first and then the lowest number. The
    /// function is safe to call in the audio path.
    #[must_use]
    pub fn best(costs: &BlockCosts) -> Self {
        let mut best = (Self::FIXED, Self::FIXED.end(costs));
        for division in (0..Self::COUNT).filter_map(Self::from_number) {
            let end = division.end(costs);
            if end < best.1 {
                best = (division, end);
            }
        }
        best.0
    }

    /// Returns whether the second core renders each track.
    #[must_use]
    pub const fn are_second(self) -> [bool; TRACKS] {
        self.are_second
    }

    /// Gives each core its tracks and the reverb.
    ///
    /// `None` stands for a part that is lost, which no core gets. A reverb beside the sum belongs
    /// to neither core, because it runs later. The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_engine::Division;
    ///
    /// let parts = Division::FIXED.share([Some('a'), None, Some('c'), None], Some("reverb"));
    /// assert_eq!(parts.first.tracks, [Some('a'), None, None, None]);
    /// assert_eq!(parts.first.reverb, None);
    /// let second = parts.second.ok_or("no work")?;
    /// assert_eq!(second.tracks, [None, None, Some('c'), None]);
    /// assert_eq!(second.reverb, Some("reverb"));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn share<T, R>(self, tracks: [Option<T>; TRACKS], reverb: Option<R>) -> CoreParts<T, R> {
        let [mut here, mut there] = [const { [const { None }; TRACKS] }; 2];
        let places = here.iter_mut().zip(&mut there).zip(self.are_second);
        for (track, ((here, there), is_second)) in tracks.into_iter().zip(places) {
            *(if is_second { there } else { here }) = track;
        }
        let (own, lent) = match self.reverb {
            ReverbPlace::First => (reverb, None),
            ReverbPlace::Second => (None, reverb),
            ReverbPlace::SecondBesideSum => (None, None),
        };
        let has_second = lent.is_some() || there.iter().any(Option::is_some);
        CoreParts {
            first: CorePart {
                tracks: here,
                reverb: own,
            },
            second: has_second.then_some(CorePart {
                tracks: there,
                reverb: lent,
            }),
        }
    }

    /// Returns the place of the reverb.
    #[must_use]
    pub const fn reverb(self) -> ReverbPlace {
        self.reverb
    }

    /// Returns when the sum and both effects of a block are done, counted from the start of its
    /// tracks.
    ///
    /// The first core counts as slower, as measured on the unit. The interrupts that it serves
    /// explain only a part of this.
    #[must_use]
    pub fn end(self, costs: &BlockCosts) -> Cycles {
        let (mut first, mut second) = (Cycles::ZERO, Cycles::ZERO);
        for (cost, is_second) in costs.tracks.into_iter().zip(self.are_second) {
            let core = if is_second { &mut second } else { &mut first };
            *core = core.plus(cost);
        }
        let sum = on_first(costs.sum_and_delay);
        let mut has_exchange = self.are_second.contains(&true);
        match self.reverb {
            ReverbPlace::First => first = first.plus(costs.reverb),
            ReverbPlace::Second => {
                second = second.plus(costs.reverb);
                has_exchange = true;
            }
            ReverbPlace::SecondBesideSum => {}
        }
        let mut end = on_first(first).max(second);
        if has_exchange {
            end = end.plus(costs::EXCHANGE);
        }
        if self.reverb == ReverbPlace::SecondBesideSum {
            end.plus(sum.max(costs.reverb)).plus(costs::EXCHANGE)
        } else {
            end.plus(sum)
        }
    }
}

/// Returns what a part costs on the first core, which took 5% to 11% longer for the same tracks on
/// the unit.
///
/// The share is a shift, because a division by another number needs a multiply with a result of 64
/// bits, which the chip can get wrong.
const fn on_first(cycles: Cycles) -> Cycles {
    /// 7% in parts of 128.
    const SLOWER: u32 = 9;
    cycles.plus(Cycles::new((cycles.number() >> 7) * SLOWER))
}
