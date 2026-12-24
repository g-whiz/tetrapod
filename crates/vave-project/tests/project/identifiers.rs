use std::{env, fs, path::Path};

use vave_mod::{
    Access, Curve, Descriptor, ModulatorKind, ModuleDescriptor, ModuleKind, Norm, Unit,
};
use vave_project::{CATALOGUE, FORMAT_VERSION, Instrument};

/// What the projects of version 1 rely on, one fact in each line.
const RECORDED: &str = include_str!("files/v1/identifiers.txt");

/// A place that belongs to no track, so no lane and no connection reaches it.
const SHARED: &str = "shared place";

static LOW_HIGH: [&str; 2] = ["Low", "High"];

static MODULE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(1), &PARAMETERS);
static PARAMETERS: [Descriptor; 3] = [
    parameter(0, "Type", Curve::Choices(&LOW_HIGH)).with_access(Access::AutomatedOnly),
    parameter(1, "Attack", Curve::Square { max: 8.0 }),
    parameter(2, "Release", Curve::Square { max: 8.0 }),
];

const fn parameter(number: u8, name: &'static str, curve: Curve) -> Descriptor {
    Descriptor::new(number, name, Unit::None, curve, Norm::ZERO)
}

fn module(kind: u8, parameters: &[Descriptor]) -> ModuleDescriptor {
    ModuleDescriptor::declare(ModuleKind::new(kind), parameters.to_vec().leak())
}

fn describe_instrument(instrument: &Instrument) -> Vec<String> {
    let mut lines = describe("instrument", instrument.module());
    let name = lines[0].clone();
    lines.extend((1..=instrument.tracks()).map(|count| format!("{name} on {count} of 4 tracks")));
    if instrument.has_chops() {
        lines.push(format!("{name} with chops"));
    }
    lines
}

fn describe(place: &str, module: &ModuleDescriptor) -> Vec<String> {
    let name = format!("{place}, module {}", module.kind().number());
    let mut lines = vec![name.clone()];
    for parameter in module.parameters() {
        let name = format!(
            "{name}, parameter {} {}",
            parameter.number(),
            parameter.name()
        );
        let scope = parameter.scope();
        if let Curve::Choices(entries) = parameter.curve() {
            lines.push(format!("{name}: {scope:?} Choices"));
            let entries = entries.iter().enumerate();
            lines.extend(entries.map(|(index, entry)| format!("{name}: entry {index} {entry}")));
        } else {
            lines.push(format!("{name}: {scope:?} {:?}", parameter.curve()));
        }
        if place.starts_with(SHARED) {
            continue;
        }
        if parameter.access() != Access::Fixed {
            lines.push(format!("{name}: takes a lane"));
        }
        if parameter.access() == Access::Modulated {
            lines.push(format!("{name}: takes a connection"));
        }
    }
    lines
}

fn present() -> Vec<String> {
    let lists = CATALOGUE.lists();
    let instruments = lists.instruments().iter().flat_map(describe_instrument);
    let places = [
        ("insert", lists.inserts()),
        ("note effects", lists.note_effects()),
        ("channel", lists.channels()),
    ];
    let of_tracks = places.into_iter().flat_map(|(place, modules)| {
        modules
            .iter()
            .flat_map(move |module| describe(place, module))
    });
    let slots = ModulatorKind::ALL.map(|kind| describe("slot", kind.descriptor()));
    let shared = (0..)
        .zip(lists.shared())
        .flat_map(|(place, modules): (u8, _)| {
            let place = format!("{SHARED} {place}");
            modules
                .iter()
                .flat_map(move |module| describe(&place, module))
        });
    instruments
        .chain(of_tracks)
        .chain(slots.into_iter().flatten())
        .chain(shared)
        .collect()
}

/// Returns the lines of `first` that `second` does not have.
fn missing<'a>(first: &[&'a str], second: &[&str]) -> Vec<&'a str> {
    let lines = first.iter().filter(|line| !second.contains(line));
    lines.copied().collect()
}

fn lines(present: &[String]) -> Vec<&str> {
    present.iter().map(String::as_str).collect()
}

/// A project of an earlier build needs each of these facts. A change gets a new kind or a
/// new parameter number, and the old one stays, or the version of the format rises.
#[test]
fn stored_identifiers_keep_their_meaning() {
    assert_eq!(FORMAT_VERSION, 1, "a new version needs a file of its own");
    let present = present();
    let recorded: Vec<_> = RECORDED.lines().collect();
    let broken = missing(&recorded, &lines(&present));
    assert!(broken.is_empty(), "no longer true: {broken:#?}");
}

/// A new line joins the file in the change that adds the module, parameter, or entry. The
/// failure writes the whole file.
#[test]
fn every_identifier_is_recorded() {
    let present = present();
    let recorded: Vec<_> = RECORDED.lines().collect();
    let added = missing(&lines(&present), &recorded);
    if !added.is_empty() {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("identifiers.txt");
        fs::write(&path, present.join("\n") + "\n").unwrap();
        panic!("{} has new lines: {added:#?}", path.display());
    }
}

#[test]
fn a_changed_identifier_breaks_a_recorded_line() {
    let [kind, attack, release] = PARAMETERS;
    let square = Curve::Square { max: 9.0 };
    let changed = [
        ("kind", module(2, &PARAMETERS)),
        (
            "number",
            module(1, &[kind, attack, parameter(3, "Release", release.curve())]),
        ),
        (
            "range",
            module(1, &[kind, parameter(1, "Attack", square), release]),
        ),
        ("scope", module(1, &[kind, attack.per_voice(), release])),
        (
            "access",
            module(
                1,
                &[kind, attack.with_access(Access::AutomatedOnly), release],
            ),
        ),
        ("removal", module(1, &[kind, attack])),
        (
            "exchange",
            module(
                1,
                &[
                    kind,
                    parameter(1, "Release", release.curve()),
                    parameter(2, "Attack", attack.curve()),
                ],
            ),
        ),
        (
            "order of a list",
            module(
                1,
                &[
                    parameter(0, "Type", Curve::Choices(&["High", "Low"])),
                    attack,
                    release,
                ],
            ),
        ),
        (
            "end of a list",
            module(
                1,
                &[
                    parameter(0, "Type", Curve::Choices(&["Low"])),
                    attack,
                    release,
                ],
            ),
        ),
    ];
    let recorded = describe("insert", &MODULE);
    for (change, module) in &changed {
        let present = describe("insert", module);
        assert!(
            !missing(&lines(&recorded), &lines(&present)).is_empty(),
            "{change}"
        );
    }
    let recorded = describe_instrument(&Instrument::new(&MODULE, 2).with_chops());
    for instrument in [
        Instrument::new(&MODULE, 1).with_chops(),
        Instrument::new(&MODULE, 2),
    ] {
        let present = describe_instrument(&instrument);
        assert!(
            !missing(&lines(&recorded), &lines(&present)).is_empty(),
            "{instrument:?}"
        );
    }
}

#[test]
fn an_addition_only_adds_lines() {
    let [_, attack, release] = PARAMETERS;
    let longer = parameter(0, "Type", Curve::Choices(&["Low", "High", "Band"]));
    let decay = parameter(3, "Decay", Curve::Square { max: 8.0 });
    let recorded = describe("insert", &MODULE);
    let present = describe("insert", &module(1, &[longer, attack, release, decay]));
    assert_eq!(missing(&lines(&recorded), &lines(&present)), [""; 0]);
    assert_eq!(
        missing(&lines(&present), &lines(&recorded)),
        [
            "insert, module 1, parameter 0 Type: entry 2 Band",
            "insert, module 1, parameter 0 Type: takes a connection",
            "insert, module 1, parameter 3 Decay: Track Square { max: 8.0 }",
            "insert, module 1, parameter 3 Decay: takes a lane",
            "insert, module 1, parameter 3 Decay: takes a connection",
        ]
    );
}
