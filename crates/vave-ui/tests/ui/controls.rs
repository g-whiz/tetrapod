use vave_ui::{Button, Control, Key, Knob};

#[test]
fn the_numbers_of_the_controls_follow_the_panel() {
    let keys = (0..27).map(|number| Control::Key(Key::new(number).unwrap()));
    let buttons = [
        Button::OctaveDown,
        Button::OctaveUp,
        Button::Fx,
        Button::Sel,
        Button::Env,
        Button::Lfo,
        Button::Edit,
        Button::Glo,
        Button::Home,
        Button::Save,
        Button::Arp,
        Button::Seq,
        Button::Play,
        Button::Rec,
    ];
    let expected: Vec<Control> = keys.chain(buttons.map(Control::Button)).collect();
    let numbered: Vec<Control> = (0..).map_while(Control::from_number).collect();
    assert_eq!(numbered, expected);
    assert_eq!(numbered.len(), usize::from(Control::COUNT));

    let knobs = [
        Knob::Select,
        Knob::Presets,
        Knob::Algorithm,
        Knob::One,
        Knob::Two,
        Knob::Three,
        Knob::Four,
    ];
    let numbered: Vec<Knob> = (0..).map_while(Knob::from_number).collect();
    assert_eq!(numbered, knobs);
}
