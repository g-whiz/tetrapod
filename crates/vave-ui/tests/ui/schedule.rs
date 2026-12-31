use vave_seq::TrackIndex;
use vave_ui::{Interface, Picture, Region, Schedule, Session, Time, Turn, canvas::Canvas};

/// A display that needs a time of its own for each step.
struct Slow {
    session: Session,
    interface: Interface,
    picture: Box<Picture>,
    schedule: Schedule,
    display: Vec<u8>,
    now: u32,
    /// Whether the last picture is complete.
    is_complete: bool,
}

impl Slow {
    fn new() -> Self {
        let mut session = Session::new();
        for number in 0..4 {
            session.set_peak(TrackIndex::new(number).unwrap(), 1.0);
        }
        Self {
            session,
            interface: Interface::new(),
            picture: Box::new(Picture::new()),
            schedule: Schedule::new(),
            display: vec![0; 240 * 240 * 2],
            now: 0,
            is_complete: true,
        }
    }

    /// Takes one step, and returns whether it has completed a picture and whether it has begun
    /// a round.
    fn step(&mut self, millis: u32) -> (bool, bool) {
        let now = Time::from_millis(self.now);
        self.now += millis;
        let round = self.schedule.round();
        let begins = self.schedule.begins_picture(now);
        assert!(
            !begins || self.is_complete,
            "there are new values before the last picture is complete"
        );
        if self.schedule.is_late(now) {
            self.interface.move_water(&self.session, round);
        }
        let shown = self.interface.shown(&self.session, now);
        let draw = |canvas: &mut Canvas<'_>| self.interface.draw(canvas, &self.session, now);
        let show = |region: Region<'_>| put(&mut self.display, &region);
        let is_complete = self
            .schedule
            .step(now, &mut self.picture, shown, draw, show);
        if is_complete {
            self.interface
                .move_water(&self.session, self.schedule.round());
        }
        let is_round = self.schedule.round() != round;
        assert!(begins || !is_round || !self.is_complete);
        self.is_complete = is_complete || self.is_complete && !begins;
        (is_complete, is_round)
    }
}

fn put(display: &mut [u8], region: &Region<'_>) {
    let width = usize::from(region.width()) * 2;
    for (row, bytes) in region.bytes().chunks(width).enumerate() {
        let start = ((usize::from(region.y()) + row) * 240 + usize::from(region.x())) * 2;
        display[start..start + width].copy_from_slice(bytes);
    }
}

#[test]
fn a_long_picture_makes_room_for_each_round_and_still_ends() {
    let mut slow = Slow::new();
    let (mut pictures, mut rounds) = (0, Vec::new());
    while slow.now < 2_000 {
        let (is_complete, is_round) = slow.step(1);
        if is_complete {
            slow.picture.forget();
            pictures += 1;
        }
        if is_round {
            rounds.push(slow.now);
        }
    }
    assert!(pictures > 1, "{pictures}");
    assert!(pictures < rounds.len(), "no picture was long enough");
    for pair in rounds.windows(2) {
        assert!((39..=60).contains(&(pair[1] - pair[0])), "{rounds:?}");
    }
}

#[test]
fn a_picture_that_is_late_does_not_make_the_next_one_wait() {
    let mut slow = Slow::new();
    let mut waits = 0;
    let mut starts = Vec::new();
    while slow.now < 2_000 {
        let now = Time::from_millis(slow.now);
        if slow.schedule.begins_picture(now) {
            starts.push(slow.now);
        }
        let is_waiting = slow.schedule.turn(now) == Turn::Nothing;
        waits += u32::from(is_waiting && starts.len() > 1);
        if slow.step(1).0 {
            slow.picture.forget();
        }
    }
    let longest = starts.windows(2).map(|pair| pair[1] - pair[0]).max();
    assert!(longest > Some(40), "no picture was late: {starts:?}");
    assert_eq!(waits, 0, "{starts:?}");
}

#[test]
fn a_picture_that_stopped_for_the_water_leaves_nothing_out() {
    let mut slow = Slow::new();
    let mut rounds = 0;
    loop {
        let (is_complete, is_round) = slow.step(4);
        rounds += usize::from(is_round);
        if is_complete {
            break;
        }
    }
    assert!(rounds > 2, "the picture did not stop");
    for _ in 0..4 {
        while !slow.step(4).0 {}
    }
    let now = Time::from_millis(slow.now);
    let mut expected = vec![0; slow.display.len()];
    let mut picture = Box::new(Picture::new());
    let shown = slow.interface.shown(&slow.session, now);
    let draw = |canvas: &mut Canvas<'_>| slow.interface.draw(canvas, &slow.session, now);
    while !picture.draw_next(shown, draw, |region| put(&mut expected, &region)) {}
    let above_the_water = 200 * 240 * 2;
    assert!(slow.display[..above_the_water] == expected[..above_the_water]);
}
