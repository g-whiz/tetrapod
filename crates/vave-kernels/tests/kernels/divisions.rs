use vave_engine::{BlockCosts, Division, ReverbPlace, overload::Cycles};
use vave_kernels::{PlayedSong, SongPlayer};

fn costs(song: PlayedSong) -> [Cycles; 4] {
    song.track_costs().map(|(_, cost)| cost)
}

/// No sampler of these songs has a second chop, so its cost changes none of their divisions.
#[test]
fn songs_with_one_chop_keep_their_divisions() {
    for (song, tracks, reverb) in [
        (PlayedSong::Busy, 0b1001, ReverbPlace::SecondBesideSum),
        (PlayedSong::Load, 0b1001, ReverbPlace::SecondBesideSum),
        (PlayedSong::Drums, 0b0101, ReverbPlace::SecondBesideSum),
        (PlayedSong::Slowest, 0b0101, ReverbPlace::SecondBesideSum),
        (PlayedSong::Changing, 0b0101, ReverbPlace::SecondBesideSum),
        (PlayedSong::ThreeKits, 0b0011, ReverbPlace::SecondBesideSum),
        (PlayedSong::KitWithChop, 0b0101, ReverbPlace::First),
    ] {
        let kept = SongPlayer::kept_division(song);
        let are_second = core::array::from_fn(|track| tracks >> track & 1 == 1);
        assert_eq!(kept, Division::new(are_second, reverb), "{song:?}");
    }
}

#[test]
fn two_chops_go_to_another_core_than_the_kit() {
    let kept = SongPlayer::kept_division(PlayedSong::TwoChops);
    let [kit, sampler, ..] = kept.are_second();
    assert_ne!(kit, sampler);
    let costs = BlockCosts::of_tracks(costs(PlayedSong::TwoChops));
    let together = Division::new([true, true, false, false], ReverbPlace::SecondBesideSum);
    assert!(kept.end(&costs) < together.end(&costs));
}
