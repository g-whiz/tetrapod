use core::cell::Cell;

use vave_seq::{
    ClipSettings, ClipStep, Command, Edit, EditError, Note, NoteLength, NoteNumber, Pitch,
    RecordSettings, StepCount, StepLength,
};
use vave_ui::canvas::{
    Area, Canvas, Colour, Layer, Palette, Pixels, ROWS, SMALL, Sprite, Unpacked, WIDTH,
};
use vave_ui::{Button, Knob, Picture, ProjectNumber, Screen, Shown, StoredProject};

use crate::stage::{Stage, black, button, clip, track, white};

/// The widest region that a step may send.
const WIDEST: u16 = 240;

#[test]
fn a_picture_without_a_change_sends_nothing() {
    let mut stage = Stage::with_demo();
    assert_eq!(stage.draw(), 240 * 240);
    assert_eq!(stage.draw(), 0);
    stage.turn(Knob::One, -4);
    let sent = stage.draw();
    assert!(
        sent > 0 && sent <= 5 * 240 * 2,
        "only the bar of the level: {sent}"
    );
}

/// Compares the display after changes with a new drawing of the same state.
#[test]
fn the_changed_regions_add_up_to_the_whole_picture() {
    let mut stage = Stage::with_demo();
    let steps: [fn(&mut Stage); 9] = [
        |stage| stage.tap(black(6)),
        |stage| stage.play(700),
        |stage| stage.tap(white(1)),
        |stage| stage.tap(black(1)),
        |stage| stage.turn(Knob::Select, 1),
        |stage| stage.tap(button(Button::Home)),
        |stage| stage.open(2, 0),
        |stage| stage.press(white(3)),
        |stage| stage.play(333),
    ];
    for step in steps {
        step(&mut stage);
        stage.draw();
        assert_eq!(stage.drawn_from(0), stage.display);
    }
}

#[test]
fn a_louder_note_in_a_melody_is_brighter_and_its_pan_changes_the_hue() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(4));
    let yellow = (0xfe27_u16).to_be_bytes();
    let mut note = |knob: Knob, detents: i8| {
        stage.turn(knob, detents);
        stage.draw();
        let inside = stage
            .display
            .chunks(240)
            .filter(|row| row[29] == yellow && row[31] != yellow)
            .nth(5);
        let pixel = u16::from_be_bytes(inside.unwrap()[35]);
        [pixel >> 11, pixel >> 6 & 0x1f, pixel & 0x1f]
    };
    let _ = note(Knob::Two, 0);
    let brightness = |colour: [u16; 3]| colour.iter().sum::<u16>();
    let quiet = note(Knob::One, -100);
    let loud = note(Knob::One, 100);
    let left = note(Knob::Two, -100);
    let right = note(Knob::Two, 100);
    assert!(brightness(quiet) < brightness(loud));
    assert!(
        left[2] > left[0] && right[0] > right[2],
        "{left:?} {right:?}"
    );
}

/// The name of a screen, and how to open it.
type View = (&'static str, fn(&mut Stage));

/// Opens a page of the first synthesizer, counted from 1.
fn open_page(stage: &mut Stage, page: u8) {
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Edit));
    stage.tap(button(Button::Edit));
    for _ in 1..page {
        stage.tap(button(Button::OctaveUp));
    }
}

/// Opens one of the pages of a chop.
fn open_chop_page(stage: &mut Stage, page: u8) {
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.tap(white(2));
    for _ in 0..page {
        stage.tap(button(Button::OctaveUp));
    }
    stage.read_waveforms();
}

/// Selects a hit of the drum kit, and opens one of its pages.
fn open_hit(stage: &mut Stage, hit: i8, page: u8) {
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Select, hit);
    stage.tap(button(Button::Edit));
    for _ in 1..page {
        stage.tap(button(Button::OctaveUp));
    }
}

/// Gives the battery a count for long enough to show it.
fn charge(stage: &mut Stage, count: u16, is_host_connected: bool) {
    stage.interface.set_battery(Some(count), is_host_connected);
    for _ in 0..3 {
        stage.wait(100);
    }
}

const VIEWS: [View; 67] = [
    ("overview with a low battery and a host", |stage| {
        charge(stage, 540, true);
        stage.turn(Knob::Select, 1);
    }),
    ("projects with an empty battery", |stage| {
        charge(stage, 500, false);
        stage
            .interface
            .offer_projects(&[StoredProject::Empty; 4], Some(ProjectNumber::default()));
        stage.tap(button(Button::Home));
    }),
    ("settings with a host", |stage| {
        charge(stage, 620, true);
        stage.chord(button(Button::Glo), button(Button::Edit));
    }),
    ("settings before a reading, in F sharp minor", |stage| {
        stage.chord(button(Button::Glo), button(Button::Edit));
        for (knob, detents) in [(Knob::Two, 6), (Knob::Three, 2), (Knob::Four, 5)] {
            stage.turn(knob, detents);
        }
    }),
    ("settings of a recording, with everything on", |stage| {
        stage.tap(button(Button::Edit));
        stage.chord(button(Button::Glo), button(Button::Rec));
        stage.turn(Knob::One, 1);
        stage.turn(Knob::Three, 1);
    }),
    ("settings of a recording, with everything off", |stage| {
        stage.tap(button(Button::Edit));
        stage.chord(button(Button::Glo), button(Button::Rec));
        stage.turn(Knob::Two, -1);
    }),
    ("count-in", |stage| {
        stage.tap(button(Button::Edit));
        stage.tap(button(Button::Rec));
        stage.tap(button(Button::Play));
        stage.play(600);
    }),
    ("a lost note", |stage| {
        let settings = ClipSettings::new(StepCount::new(16).unwrap(), StepLength::Sixteenth);
        let clip = clip(2, 3);
        stage.session.edit(&Edit::Settings(clip, settings)).unwrap();
        for step in 0..16 {
            for number in 100..108 {
                let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
                let step = ClipStep::new(step).unwrap();
                let note = Note::new(step, NoteLength::new(10).unwrap(), pitch);
                let added = stage.session.edit(&Edit::Note(clip, note));
                assert!(matches!(added, Ok(()) | Err(EditError::StepFull)));
            }
        }
        let settings = RecordSettings::DEFAULT.with_count_in(false);
        stage.session.command(Command::RecordSettings(settings));
        stage.open(2, 3);
        stage.tap(button(Button::Rec));
        stage.tap(button(Button::Play));
        stage.play(100);
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, 0);
        stage.tap(button(Button::Edit));
        stage.press(white(0));
        stage.play(100);
        stage.release(white(0));
        for _ in 0..20 {
            stage.play(10);
        }
    }),
    ("overview with a loud hit", |stage| {
        for _ in 0..20 {
            stage.session.set_peak(track(1), 0.5);
            stage.play(40);
        }
    }),
    ("overview", |stage| {
        stage.tap(black(6));
        stage.play(2_000);
        stage.tap(black(7));
    }),
    ("mixer", |stage| {
        stage.tap(black(1));
        stage.tap(white(0));
        stage.tap(white(5));
        stage.turn(Knob::Select, 1);
        stage.turn(Knob::Three, -20);
    }),
    ("effects", |stage| stage.tap(black(2))),
    ("kit", |stage| stage.tap(button(Button::Edit))),
    ("synthesizer", |stage| {
        stage.turn(Knob::Select, 2);
        stage.tap(button(Button::Edit));
    }),
    ("page 1 of a synthesizer", |stage| open_page(stage, 1)),
    ("page 2 of a synthesizer", |stage| open_page(stage, 2)),
    ("page 3 of a synthesizer", |stage| open_page(stage, 3)),
    ("page 4 of a synthesizer", |stage| open_page(stage, 4)),
    ("page 5 of a synthesizer", |stage| open_page(stage, 5)),
    ("page 6 of a synthesizer", |stage| open_page(stage, 6)),
    ("page 7 of a synthesizer", |stage| open_page(stage, 7)),
    ("high-pass filter", |stage| {
        open_page(stage, 4);
        stage.turn(Knob::One, 4);
    }),
    ("unison", |stage| {
        open_page(stage, 6);
        stage.turn(Knob::One, 1);
        stage.turn(Knob::Two, 1);
    }),
    ("glide", |stage| {
        open_page(stage, 7);
        stage.turn(Knob::One, 60);
        stage.turn(Knob::Two, 1);
        stage.turn(Knob::Three, 1);
    }),
    ("legato", |stage| {
        open_page(stage, 7);
        stage.turn(Knob::One, 60);
        stage.turn(Knob::Four, 1);
    }),
    ("engines", |stage| {
        stage.turn(Knob::Select, 2);
        stage.tap(button(Button::Edit));
        stage.turn(Knob::Algorithm, 1);
    }),
    ("third engine", |stage| {
        stage.turn(Knob::Select, 3);
        stage.tap(button(Button::Edit));
        stage.turn(Knob::Algorithm, 1);
        stage.turn(Knob::Algorithm, 2);
    }),
    ("tone of a kick", |stage| open_hit(stage, 0, 1)),
    ("driven tone of a tom", |stage| {
        open_hit(stage, 6, 1);
        stage.turn(Knob::Three, 30);
    }),
    ("sweep of a kick", |stage| {
        open_hit(stage, 0, 2);
        stage.turn(Knob::Three, 60);
    }),
    ("click of a kick", |stage| open_hit(stage, 0, 3)),
    ("place of a kick", |stage| open_hit(stage, 0, 4)),
    ("tones of a snare", |stage| {
        open_hit(stage, 1, 2);
        stage.turn(Knob::Four, 15);
    }),
    ("closed hi-hat", |stage| open_hit(stage, 3, 1)),
    ("place of an open hi-hat", |stage| {
        open_hit(stage, 4, 2);
        stage.turn(Knob::Two, -20);
    }),
    ("cowbell", |stage| {
        open_hit(stage, 7, 1);
        stage.turn(Knob::One, 40);
        stage.turn(Knob::Four, 20);
    }),
    ("clap", |stage| open_hit(stage, 2, 1)),
    ("tail of a cymbal", |stage| open_hit(stage, 5, 2)),
    ("drum steps", |stage| {
        stage.open(0, 0);
        stage.press(white(0));
    }),
    ("chops", |stage| {
        stage.open(1, 3);
        for chop in 0..16 {
            stage.tap(white(chop));
            stage.turn(Knob::Select, 1);
        }
    }),
    ("melody", |stage| stage.open(3, 0)),
    ("low melody", |stage| {
        stage.open(2, 0);
        stage.press(white(0));
        stage.turn(Knob::Select, 20);
        stage.turn(Knob::Algorithm, i8::MIN);
    }),
    ("sampler", |stage| {
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Edit));
        stage.tap(white(5));
    }),
    ("chop", |stage| {
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Edit));
        stage.chord(white(2), button(Button::Edit));
    }),
    ("close chop", |stage| {
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Edit));
        stage.chord(white(2), button(Button::Edit));
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Select, 1);
        stage.turn(Knob::Three, 9);
    }),
    ("projects", |stage| {
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, 1);
    }),
    ("save question", |stage| {
        stage.turn(Knob::One, 1);
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Sel));
    }),
    ("red button", |stage| {
        stage.turn(Knob::One, 1);
        stage.tap(button(Button::Home));
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Sel));
        stage.turn(Knob::Select, 1);
    }),
    ("large drum roll", |stage| {
        stage.open(0, 0);
        stage.press(white(0));
        stage.turn(Knob::Select, 2);
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::Two, 4);
        stage.turn(Knob::Four, 1);
    }),
    ("large note", |stage| {
        stage.open(2, 0);
        stage.press(white(0));
        stage.turn(Knob::Presets, 1);
        stage.turn(Knob::One, -9);
    }),
    ("values of a note", |stage| {
        stage.open(2, 0);
        stage.press(white(0));
        for (knob, detents) in [(Knob::Two, 9), (Knob::Three, -5), (Knob::Four, -7)] {
            stage.turn(knob, detents);
        }
        stage.tap(button(Button::Edit));
    }),
    ("repeats of a note", |stage| {
        stage.open(0, 0);
        stage.press(white(0));
        stage.turn(Knob::Presets, 1);
        for (knob, detents) in [(Knob::One, -9), (Knob::Two, 4), (Knob::Four, 1)] {
            stage.turn(knob, detents);
        }
        stage.tap(button(Button::Edit));
    }),
    ("passes of a held step", |stage| {
        stage.tap(white(4));
        stage.play(100);
        stage.open(1, 0);
        stage.press(white(0));
        stage.turn(Knob::Presets, 2);
        stage.turn(Knob::Two, -1);
    }),
    ("passes of a note", |stage| {
        stage.open(3, 0);
        stage.press(white(0));
        stage.turn(Knob::Presets, 2);
        stage.turn(Knob::One, -1);
        stage.turn(Knob::Three, -1);
        stage.tap(button(Button::Edit));
    }),
    ("numbers of the passes of a note", |stage| {
        stage.open(3, 0);
        stage.press(white(0));
        stage.turn(Knob::Presets, 2);
        stage.turn(Knob::Two, -1);
        stage.turn(Knob::Presets, -1);
        stage.tap(button(Button::Edit));
    }),
    ("empty clip", |stage| {
        stage.session.edit(&Edit::Clear(clip(1, 2))).unwrap();
        stage.tap(white(6));
    }),
    ("projects that nothing can open", |stage| {
        stage
            .interface
            .offer_projects(&[StoredProject::Unreadable; 4], None);
    }),
    ("project actions", |stage| {
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Edit));
    }),
    ("project actions without a free place", |stage| {
        stage
            .interface
            .offer_projects(&[StoredProject::Unreadable; 4], None);
        stage.tap(button(Button::Edit));
    }),
    ("question before a deletion", |stage| {
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Edit));
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Sel));
    }),
    ("grid of the chops", |stage| {
        open_chop_page(stage, 4);
        stage.turn(Knob::One, 1);
        stage.tap(button(Button::Home));
        stage.read_waveforms();
    }),
    ("sound of a chop", |stage| {
        open_chop_page(stage, 1);
        stage.turn(Knob::Three, -12);
        stage.read_waveforms();
    }),
    ("stretch of a chop", |stage| {
        open_chop_page(stage, 2);
        stage.turn(Knob::One, 2);
        stage.turn(Knob::Three, -20);
        stage.turn(Knob::Four, 12);
        stage.read_waveforms();
    }),
    ("pitch of a chop", |stage| {
        stage.open(1, 0);
        stage.press(white(0));
        stage.turn(Knob::Three, -12);
        stage.tap(button(Button::Edit));
    }),
    ("shot", |stage| {
        open_chop_page(stage, 4);
        stage.turn(Knob::Two, 30);
        stage.read_waveforms();
    }),
    ("envelope of a chop", |stage| {
        open_chop_page(stage, 4);
        stage.turn(Knob::One, 1);
        stage.turn(Knob::Three, 60);
        stage.turn(Knob::Four, 40);
        stage.read_waveforms();
    }),
    ("choke of a chop", |stage| {
        open_chop_page(stage, 3);
        stage.turn(Knob::Three, 1);
        stage.read_waveforms();
    }),
];

/// The checksums of the pictures in the next test, in the order of [`VIEWS`]. A change
/// of what a screen shows changes them. Look at the new picture before a new checksum
/// goes in here.
const CHECKSUMS: [u32; VIEWS.len()] = [
    0x4e6d_ad81,
    0x59b3_e5f4,
    0x1f2d_4a35,
    0xefc9_a1be,
    0x1b9e_5968,
    0xa68b_a04b,
    0xfb08_231c,
    0x87dd_d8e1,
    0x21e5_16db,
    0x07b9_51f3,
    0x2543_5b6a,
    0x5ca0_1843,
    0x4156_1cb8,
    0x23ec_f63a,
    0x6fb4_3dd7,
    0xeb0a_88f0,
    0x8ffa_a5ef,
    0x7e37_6520,
    0x1961_8221,
    0xe379_4b74,
    0xddf4_4006,
    0xd127_d713,
    0xa1a1_a988,
    0x3665_5ac2,
    0x471d_2da7,
    0x16c0_702d,
    0x154b_06ec,
    0x240d_ed0c,
    0x2801_e1ee,
    0xdcd1_3482,
    0x303f_0647,
    0x53ba_f250,
    0xff1c_d3c0,
    0x46fc_ae30,
    0x185f_66cf,
    0x16ee_2b2c,
    0xb3b7_ac9f,
    0x274b_08de,
    0x0b3f_23e5,
    0x7576_4b80,
    0x27ac_1a20,
    0xc5b6_2a29,
    0xa5d3_38aa,
    0xa137_96af,
    0x2a81_6ade,
    0xab3d_341c,
    0x1bfc_acbc,
    0x3d19_0e10,
    0x12b4_91ed,
    0x5421_937d,
    0xe84d_99cc,
    0xfae6_45a9,
    0x2609_210e,
    0x175c_065d,
    0xc501_7c93,
    0x799e_41f0,
    0x1ed1_960a,
    0x6207_fbff,
    0xf2dc_05c2,
    0xbb51_2b9d,
    0xd779_642a,
    0x2159_f8e7,
    0x027e_70a7,
    0x250e_c125,
    0x5ace_c8d5,
    0x8f78_0090,
    0xcc2c_b5ee,
];

fn checksum(picture: &[[u8; 2]]) -> u32 {
    let bytes = picture.as_flattened().iter();
    bytes.fold(0x811c_9dc5, |sum, byte| {
        (sum ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Draws every screen in strips that start elsewhere, so that a shape which is left
/// out of a strip that it touches shows. Also compares each picture with the one that
/// was looked at.
#[test]
fn no_screen_depends_on_where_its_strips_start() {
    let mut pictures = Vec::new();
    for (name, open) in VIEWS {
        let mut stage = Stage::with_projects();
        stage.interface.set_asks_to_save(true);
        open(&mut stage);
        stage.draw();
        let picture = stage.drawn_from(0);
        for first in -7..0 {
            assert!(stage.drawn_from(first) == picture, "{name} from {first}");
        }
        assert!(
            !pictures.contains(&picture),
            "{name} looks like another one"
        );
        pictures.push(picture);
    }
    let checksums: Vec<u32> = pictures.iter().map(|picture| checksum(picture)).collect();
    assert!(checksums == CHECKSUMS, "{checksums:#010x?}");
}

/// A firmware with one step in each block of 128 frames has 40 of them in 0.12 s. The mode of a
/// chop changes all four values and the waveform at once, and a turn of its knob changes it only
/// once, so that picture may take 0.16 s. Both include the time to unpack characters that are new on the
/// display.
#[test]
fn a_turn_on_a_page_of_a_sound_takes_few_steps() {
    const MOST: usize = 40;
    const MODE: usize = 54;
    let steps = |stage: &mut Stage| {
        stage.read_waveforms();
        1 + core::iter::from_fn(|| (!stage.draw_step().0).then_some(())).count()
    };
    let synthesizer = (1..8).map(|page| ("synthesizer", None, page));
    let chop = (1..5).map(|page| ("chop", None, page));
    let hits = (0..8).flat_map(|hit| (1..5).map(move |page| ("hit", Some(hit), page)));
    let mut slow = Vec::new();
    for (name, hit, page) in synthesizer.chain(chop).chain(hits) {
        let mut stage = Stage::with_demo();
        match hit {
            Some(hit) => open_hit(&mut stage, hit, page),
            None if name == "chop" => open_chop_page(&mut stage, page),
            None => open_page(&mut stage, page),
        }
        let opened = steps(&mut stage);
        let turns = [
            (Knob::One, 3),
            (Knob::Two, 9),
            (Knob::Three, -5),
            (Knob::Four, 12),
        ];
        let turns = turns.map(|(knob, detents)| {
            stage.turn(knob, detents);
            steps(&mut stage)
        });
        let most = [
            if (name, page) == ("chop", 4) {
                MODE
            } else {
                MOST
            },
            MOST,
            MOST,
            MOST,
        ];
        if turns.iter().zip(most).any(|(steps, most)| *steps > most) {
            slow.push((name, hit, page, opened, turns));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}

#[test]
fn a_forgotten_picture_is_sent_again() {
    let mut stage = Stage::with_demo();
    stage.draw();
    stage.forget_picture();
    assert_eq!(stage.draw(), 240 * 240);
}

#[test]
fn the_page_and_the_rows_of_a_melody_follow_the_selected_step() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.tap(white(0));
    let near = stage.drawn_from(0);
    stage.turn(Knob::Select, 20);
    let far = stage.drawn_from(0);
    let selected = near[240 * 4 + 30];
    let frames = |picture: &[[u8; 2]]| [30, 90].map(|x| picture[240 * 4 + x] == selected);
    assert_eq!(
        (frames(&near), frames(&far)),
        ([true, false], [false, true])
    );
    stage.turn(Knob::Select, -20);
    assert_eq!(stage.drawn_from(0), near);
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::Algorithm, 60);
    stage.turn(Knob::Select, -1);
    let is_marked = |picture: &[[u8; 2]]| {
        let rows = picture.chunks(240).skip(22).take(190);
        rows.filter(|row| row[10] == selected).count() == 12
    };
    assert!(
        is_marked(&stage.drawn_from(0)),
        "the note scrolls into view"
    );
}

#[test]
fn a_melody_scrolls_by_a_row_an_octave_or_to_its_highest_note() {
    let first_marked = |stage: &Stage| {
        let picture = stage.drawn_from(0);
        let yellow = (0xfe27_u16).to_be_bytes();
        let mut rows = picture.chunks(240).enumerate().skip(22);
        rows.find(|(_, row)| row[10] == yellow).map(|(row, _)| row)
    };
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.tap(white(0));
    let row = first_marked(&stage).unwrap();
    stage.tap(button(Button::OctaveDown));
    assert_eq!(first_marked(&stage), Some(row - 12 * 13));
    stage.turn(Knob::Algorithm, 3);
    assert_eq!(first_marked(&stage), Some(row - 9 * 13));

    let mut stage = Stage::with_demo();
    stage.open(3, 0);
    let highest_at_the_first_step = row - 13 * 13 + (72 + 2 - 67) * 13;
    assert_eq!(first_marked(&stage), Some(highest_at_the_first_step));
}

#[test]
fn a_meter_falls_slowly_to_nothing() {
    let mut stage = Stage::new();
    stage.tap(black(1));
    let silent = stage.drawn_from(0);
    stage.session.set_peak(track(0), 1.0);
    let loud = stage.drawn_from(0);
    assert_ne!(loud, silent);
    for _ in 0..64 {
        stage.session.set_peak(track(0), 0.0);
    }
    let falling = stage.drawn_from(0);
    assert!(falling != silent && falling != loud);
    for _ in 0..64 {
        stage.session.set_peak(track(0), 0.0);
    }
    assert_eq!(stage.drawn_from(0), silent);
}

#[test]
fn a_change_of_any_channel_or_of_the_order_of_pixels_is_sent() {
    let looks: [fn(i16) -> Colour; 5] = [
        |_| Colour::new(0, 0, 0),
        |_| Colour::new(128, 0, 0),
        |_| Colour::new(0, 0, 128),
        |x| Colour::new(0, 0, if x % 2 == 0 { 8 } else { 16 }),
        |x| Colour::new(0, 0, if x % 2 == 0 { 16 } else { 8 }),
    ];
    let mut picture = Picture::new();
    for (number, look) in (0..).zip(looks) {
        let mut sent = 0;
        let mut is_complete = false;
        while !is_complete {
            let draw = |canvas: &mut Canvas<'_>| {
                for x in 0..240 {
                    canvas.fill(Area::new(x, 0, 1, 240), look(x));
                }
            };
            is_complete = picture.draw_next(Shown::other(number), draw, |region| {
                sent += region.bytes().len();
            });
        }
        assert_eq!(sent, 240 * 240 * 2);
    }
}

static TILE: Sprite = {
    static COLOURS: Palette = Palette::new(&[Colour::new(99, 0, 0), Colour::new(0, 99, 0)]);
    Sprite::new(4, &COLOURS, &[0x12, 0x01, 0x11, 0x02])
};

/// A shape with random numbers: its kind, its area, its corner, a part, and its colour.
#[derive(Clone, Copy)]
struct RandomShape([i16; 8]);

impl RandomShape {
    fn draw(self, canvas: &mut Canvas<'_>) {
        let [kind, x, y, width, height, radius, part, colour] = self.0;
        let area = Area::new(x, y, width, height);
        let shade = u8::try_from(colour * 60).unwrap();
        let colour = Colour::new(shade, 255 - shade, 90);
        match kind {
            0 => canvas.fill(area, colour),
            1 => canvas.rounded(area, radius, colour),
            2 => canvas.frame(area, radius, 2, colour),
            3 => canvas.frame_part(area, (radius, 2), colour, 2 * part),
            4 => canvas.fine(
                Area::new(x * 16 + part, y * 16 + radius, width * 5, height * 5),
                colour,
            ),
            5..=8 => {
                let row = |column: i16| {
                    let way = (column - part).max(0) * radius;
                    y * 16 + way.min(height * 16)
                };
                let layer = match kind {
                    5 => {
                        let lines = (0..width).map(|column| (row(column), (y + height) * 16));
                        return canvas.lines(area, lines, colour);
                    }
                    6 => Layer::Below(colour),
                    7 => Layer::BothSides(colour),
                    _ => Layer::Line(20, colour),
                };
                canvas.curve(area, &[layer], 100, |rows| {
                    for (row_of, column) in rows.iter_mut().zip(-1..) {
                        *row_of = row(column);
                    }
                });
            }
            9 => {
                let ends = [x + part % width, x + width, x + width + radius];
                let shades = [colour, Colour::new(9, 9, 200), Colour::new(200, 9, 9)];
                let stripes: Vec<_> = ends.into_iter().zip(shades).collect();
                canvas.stripes(area, &stripes);
            }
            10 => canvas.sprite(&TILE, (x, y), radius % 2 == 1),
            11 => {
                let row = |column: i16| y + ((column - part).max(0) * radius).min(height);
                let crest = Colour::new(9, shade, 200);
                let row = |column: i16| u8::try_from(row(column).clamp(0, 255)).unwrap();
                let surface: Vec<u8> = (0..width).map(row).collect();
                canvas.ground(area, &surface, crest, colour);
            }
            _ => canvas.text(
                &SMALL,
                ["1", "R108", "C#2"][usize::from(shade / 100)],
                (x, y),
                colour,
            ),
        }
    }
}

/// Changes one number of one shape at a time, and compares the display with a new
/// drawing of all shapes.
#[test]
fn every_change_of_any_shape_reaches_the_display() {
    let mut random = 3_u32;
    let mut below = |end: i16| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        i16::try_from((random >> 8) % u32::from(end.unsigned_abs())).unwrap()
    };
    let ends = [13, 260, 260, 120, 120, 14, 210, 5];
    let offsets = [0, -10, -10, 1, 1, 0, 0, 0];
    let mut shapes = [RandomShape([0; 8]); 9];
    let mut picture = Picture::new();
    let mut display = vec![[0; 2]; 240 * 240];
    for round in 0..3_000 {
        let number = usize::from(below(8).unsigned_abs());
        let shape = &mut shapes[usize::from(below(9).unsigned_abs())].0;
        if round % 4 == 0 {
            *shape = core::array::from_fn(|number| below(ends[number]) + offsets[number]);
        } else if round % 4 < 3 {
            let lowest = offsets[number];
            let near = shape[number] + below(3) - 1;
            shape[number] = near.clamp(lowest, ends[number] + lowest - 1);
        } else {
            shape[number] = below(ends[number]) + offsets[number];
        }
        let draw = |canvas: &mut Canvas<'_>| {
            canvas.clear(Colour::new(0, 0, 0));
            for shape in shapes {
                shape.draw(canvas);
            }
        };
        let mut is_complete = false;
        while !is_complete {
            is_complete = picture.draw_next(Shown::other(round), draw, |region| {
                let width = usize::from(region.width());
                let start = usize::from(region.y()) * 240 + usize::from(region.x());
                for (row, pixels) in region.bytes().as_chunks().0.chunks(width).enumerate() {
                    display[start + row * 240..][..width].copy_from_slice(pixels);
                }
            });
        }
        let mut expected = Vec::new();
        let mut shapes = Unpacked::new();
        for top in (0..240).step_by(ROWS) {
            let mut pixels: Pixels = [[0; WIDTH]; ROWS];
            draw(&mut Canvas::new(&mut pixels, &mut shapes, top));
            expected.extend(pixels.into_iter().flatten().map(u16::to_be_bytes));
        }
        assert!(display == expected, "round {round}: a change is missing");
    }
}

/// Each of the four clips moves the end of its line, which touches at most three tiles
/// at a corner.
#[test]
fn a_playing_clip_redraws_only_what_moves() {
    const TILE: usize = 30 * ROWS;
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(2_000);
    stage.draw();
    let mut most = 0;
    for _ in 0..60 {
        stage.play(33);
        most = most.max(stage.draw());
        assert_eq!(stage.draw(), 0);
    }
    assert!((1..=4 * 3 * TILE).contains(&most), "overview: {most}");
}

/// Compares the strips that are named from what a screen shows with a search through all
/// of them, on every screen and with clips that play, wait, and change. Each step names
/// the screen that it opens and tells whether something moves there by itself, apart from the
/// water of the overview.
#[test]
fn no_strip_with_a_change_is_left_out() {
    type Case = (Screen, bool, fn(&mut Stage));
    let steps: [Case; 24] = [
        (Screen::Overview, true, |stage| stage.tap(black(6))),
        (Screen::Overview, true, |stage| stage.tap(white(1))),
        (Screen::Overview, true, |stage| stage.tap(white(6))),
        (Screen::Mixer, true, |stage| stage.tap(black(1))),
        (Screen::Overview, true, |stage| {
            stage.tap(button(Button::Home));
        }),
        (Screen::Steps, true, |stage| stage.open(0, 1)),
        (Screen::Steps, true, |stage| stage.turn(Knob::Presets, 1)),
        (Screen::Steps, true, |stage| stage.open(1, 2)),
        (Screen::Steps, true, |stage| stage.open(2, 0)),
        (Screen::Steps, true, |stage| stage.turn(Knob::Select, 16)),
        (Screen::Steps, true, |stage| stage.press(white(3))),
        (Screen::Track, false, |stage| {
            stage.open_track();
        }),
        (Screen::Track, false, |stage| {
            stage.tap(button(Button::Play));
        }),
        (Screen::Track, false, |stage| {
            stage.tap(button(Button::Home));
            stage.turn(Knob::Select, -1);
            stage.tap(button(Button::Edit));
        }),
        (Screen::Chop, false, |stage| {
            stage.chord(white(3), button(Button::Edit));
        }),
        (Screen::Chop, false, |stage| stage.turn(Knob::Four, 2)),
        (Screen::Projects, false, |stage| {
            stage.tap(button(Button::Home));
            stage.tap(button(Button::Home));
            stage.turn(Knob::One, 1);
            stage.tap(button(Button::Home));
        }),
        (Screen::Projects, false, |stage| stage.turn(Knob::Select, 1)),
        (Screen::SaveQuestion, false, |stage| {
            stage.tap(button(Button::Sel));
        }),
        (Screen::Overview, false, |stage| {
            stage.tap(button(Button::Save));
        }),
        (Screen::ProjectActions, false, |stage| {
            stage.tap(button(Button::Home));
            stage.turn(Knob::Select, -1);
            stage.tap(button(Button::Edit));
        }),
        (Screen::ProjectActions, false, |stage| {
            stage.turn(Knob::Select, 1);
        }),
        (Screen::DeleteQuestion, false, |stage| {
            stage.tap(button(Button::Sel));
        }),
        (Screen::Projects, false, |stage| {
            stage.tap(button(Button::Sel));
        }),
    ];
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    let mut searched = Picture::new();
    let mut searched_display = stage.display.clone();
    let mut number = 0;
    for (place, (screen, is_moving, step)) in steps.into_iter().enumerate() {
        step(&mut stage);
        assert_eq!(stage.interface.screen(), screen, "step {place}");
        let mut moved = 0;
        for round in 0..180 {
            number += 1;
            for on in 0..4 {
                let peak = f32::from(u8::try_from((number * 7 + on * 31) % 100).unwrap()) / 100.0;
                stage
                    .session
                    .set_peak(track(u8::try_from(on).unwrap()), peak);
            }
            stage.read_waveforms();
            let expected = stage.draw_searched(&mut searched, &mut searched_display, number);
            let above_the_water = ..216 * 240;
            let before = stage.display[above_the_water].to_vec();
            let sent = stage.draw();
            assert!(
                stage.display == searched_display,
                "step {place}, round {round}"
            );
            if screen != Screen::Overview {
                assert_eq!(sent, expected, "step {place}, round {round}");
            }
            let is_moved = if screen == Screen::Overview {
                stage.display[above_the_water] != before
            } else {
                expected > 0
            };
            if round > 0 {
                moved += usize::from(is_moved);
            }
            stage.play(41);
        }
        assert_eq!(moved > 20, is_moving, "step {place} moved {moved} times");
    }
}

/// The playhead leaves the page in view and comes back, and the pages above follow it.
#[test]
fn the_playhead_leaves_no_trace_when_it_changes_the_page() {
    for on in 0..4 {
        let mut stage = Stage::with_demo();
        stage.tap(black(7));
        stage.play(3_000);
        stage.open(on, 1);
        let settings = ClipSettings::new(StepCount::new(32).unwrap(), StepLength::Sixteenth);
        let edit = Edit::Settings(clip(on, 1), settings);
        stage.session.edit(&edit).unwrap();
        stage.draw();
        let mut pages = Vec::new();
        for _ in 0..200 {
            stage.play(23);
            stage.draw();
            assert!(stage.drawn_from(0) == stage.display, "track {on}");
            let status = stage.session.status(&stage.patches).track(track(on));
            pages.push(status.position().unwrap().step().number() / 16);
        }
        pages.dedup();
        assert!(pages.len() >= 3, "track {on} plays the pages {pages:?}");
    }
}

/// The shapes that a step only counts take time too, so it goes through them a few times at
/// most. It sends at most one limited part of a strip.
#[test]
fn a_step_does_a_limited_amount_of_work() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(2_000);
    let mut picture = Picture::new();
    let mut round = |stage: &Stage| {
        let (now, calls) = (stage.time(), Cell::new(0));
        let mut steps = 0;
        let mut is_complete = false;
        while !is_complete {
            let before = calls.get();
            let mut regions = 0;
            is_complete = picture.draw_next(
                stage.interface.shown(&stage.session, now),
                |canvas| {
                    calls.set(calls.get() + 1);
                    stage.interface.draw(canvas, &stage.session, now);
                },
                |region| {
                    regions += 1;
                    assert!(region.width() <= WIDEST, "{} pixels", region.width());
                },
            );
            assert!(calls.get() - before <= 5, "{} calls", calls.get() - before);
            assert!(regions <= 1, "{regions} regions");
            steps += 1;
        }
        (steps, calls.get())
    };
    let (steps, calls) = round(&stage);
    assert!(steps < calls, "{steps} steps and {calls} calls");
    for _ in 0..3 {
        assert_eq!(round(&stage), (1, 0), "nothing changed");
    }
}

/// The content differs between the search and the drawing, and then it is the old one
/// again.
#[test]
fn a_change_between_two_steps_reaches_the_display() {
    let mut picture = Picture::new();
    let mut display = vec![0; 240 * 240 * 2];
    let mut step = |number: u32, shade: u8| {
        picture.draw_next(
            Shown::other(number),
            |canvas| canvas.clear(Colour::new(shade, 0, 0)),
            |region| {
                let width = usize::from(region.width()) * 2;
                let start = (usize::from(region.y()) * 240 + usize::from(region.x())) * 2;
                for (row, bytes) in region.bytes().chunks(width).enumerate() {
                    display[start + row * 480..][..width].copy_from_slice(bytes);
                }
            },
        )
    };
    step(1, 0);
    step(2, 255);
    while !step(3, 0) {}
    while !step(3, 0) {}
    assert!(display.iter().all(|byte| *byte == 0));
}

/// A tap on a note from an earlier step removes it only when no second tap can follow, which no event
/// marks.
#[test]
fn a_change_without_an_event_reaches_the_display() {
    let mut stage = Stage::with_demo();
    stage.open(2, 0);
    stage.turn(Knob::Select, 3);
    let before = stage.notes(2, 0).len();
    stage.tap(white(0));
    stage.draw();
    assert_eq!(stage.notes(2, 0).len(), before);
    stage.wait(250);
    assert!(stage.draw() > 0);
    assert_eq!(stage.notes(2, 0).len(), before - 1);
    assert_eq!(stage.drawn_from(0), stage.display);
}

#[test]
fn another_screen_is_drawn_once_from_the_top_to_the_bottom() {
    let mut stage = Stage::with_demo();
    stage.draw();
    let mut picture = Picture::new();
    let step = |stage: &Stage, picture: &mut Picture| {
        let now = stage.time();
        let mut place = None;
        let is_complete = picture.draw_next(
            stage.interface.shown(&stage.session, now),
            |canvas| stage.interface.draw(canvas, &stage.session, now),
            |region| place = Some((region.y(), region.x())),
        );
        (is_complete, place)
    };
    for _ in 0..31 {
        step(&stage, &mut picture);
    }
    stage.tap(black(1));
    let mut places = Vec::new();
    loop {
        let (is_complete, place) = step(&stage, &mut picture);
        places.extend(place);
        if is_complete {
            break;
        }
    }
    assert_eq!(places.first(), Some(&(0, 0)));
    assert!(places.is_sorted());
    assert!(places.len() <= 60);
}

/// Fills a clip with 128 notes that lie over each other on all pages.
fn fill(stage: &mut Stage, on: u8) {
    for number in 0..128 {
        let step = ClipStep::new(number / 2 % 64).unwrap();
        let length = NoteLength::new(16 * 240).unwrap();
        let sound = if on < 2 { number % 8 } else { 40 + number % 24 };
        let pitch = Pitch::Note(NoteNumber::new(sound).unwrap());
        let edit = Edit::Note(clip(on, 0), Note::new(step, length, pitch));
        stage.session.edit(&edit).unwrap();
    }
}

/// A canvas that stops after a few cycles and goes on from there draws the same pixels as
/// one that draws everything at once. While a shape is unpacked, it goes on with the same one.
#[test]
fn a_picture_in_parts_is_the_same_as_a_whole_one() {
    let mut stage = Stage::new();
    for on in 0..4 {
        fill(&mut stage, on);
    }
    for on in 0..5 {
        if on < 4 {
            stage.open(on, 0);
        } else {
            stage.tap(button(Button::Home));
            stage.tap(button(Button::Home));
        }
        let whole = stage.drawn_from(0);
        for (cycles, columns) in [(1, (0, 240)), (30_000, (120, 240))] {
            let mut most = 0;
            let mut shapes = Unpacked::new();
            for top in (0..240).step_by(ROWS) {
                let mut pixels: Pixels = [[0; WIDTH]; ROWS];
                let (mut place, mut passes) = (Some(0), 0);
                while let Some(first) = place {
                    let canvas = Canvas::part(&mut pixels, &mut shapes, top, columns);
                    let mut canvas = canvas.limited(first, cycles);
                    let now = stage.time();
                    stage.interface.draw(&mut canvas, &stage.session, now);
                    place = canvas.rest();
                    passes += 1;
                    assert!(place.is_none_or(|place| place >= first), "a step back");
                    assert!(passes < 10_000, "no progress");
                }
                most = most.max(passes);
                let row = usize::try_from(top).unwrap();
                let (first, end) = (columns.0.unsigned_abs(), columns.1.unsigned_abs());
                let columns = usize::from(first)..usize::from(end);
                for (pixels, whole) in pixels.iter().zip(whole.chunks(240).skip(row)) {
                    let pixels = pixels[columns.clone()]
                        .iter()
                        .map(|pixel| pixel.to_be_bytes());
                    assert!(
                        pixels.eq(whole[columns.clone()].iter().copied()),
                        "track {on}"
                    );
                }
            }
            assert!(most > 2, "{most} passes");
        }
    }
}

/// A strip with many shapes changes while its search and its drawing go on.
#[test]
fn a_change_between_the_parts_of_a_strip_reaches_the_display() {
    let mut stage = Stage::new();
    fill(&mut stage, 3);
    stage.open(3, 0);
    stage.draw();
    let mut picture = Picture::new();
    let mut display = vec![[0; 2]; 240 * 240];
    let mut is_complete = false;
    for step in 0..6_000 {
        if step < 3_000 && step % 7 == 0 {
            stage.turn(Knob::Select, if step % 2 == 0 { 1 } else { -1 });
        }
        let now = stage.time();
        is_complete = picture.draw_next(
            stage.interface.shown(&stage.session, now),
            |canvas| stage.interface.draw(canvas, &stage.session, now),
            |region| {
                let width = usize::from(region.width());
                let start = usize::from(region.y()) * 240 + usize::from(region.x());
                for (row, pixels) in region.bytes().as_chunks().0.chunks(width).enumerate() {
                    display[start + row * 240..][..width].copy_from_slice(pixels);
                }
            },
        );
    }
    assert!(is_complete);
    assert_eq!(display, stage.drawn_from(0));
}

/// Returns how often the clip that plays on track 0 changes its colour in four beats.
fn colour_changes(stage: &mut Stage) -> usize {
    let red = (0xda69_u16).to_be_bytes();
    let mut seen = Vec::new();
    for _ in 0..110 {
        stage.play(12);
        stage.draw();
        let pixels = stage.display.iter().filter(|pixel| **pixel == red).count();
        seen.push(pixels > 900);
    }
    assert_eq!(stage.drawn_from(0), stage.display);
    seen.windows(2).filter(|pair| pair[0] != pair[1]).count()
}

#[test]
fn a_playing_clip_flashes_on_the_display_only_while_it_waits_for_its_end() {
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(20);
    assert_eq!(colour_changes(&mut stage), 0);
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.play(20);
    stage.tap(white(0));
    let changes = colour_changes(&mut stage);
    assert!((11..=17).contains(&changes), "{changes} changes");
}
