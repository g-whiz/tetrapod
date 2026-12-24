//! The main loop, which carries out the commands with the project store.

use static_cell::ConstStaticCell;
use vave_hal::{Hardware, Reporter, StoreFlash};
use vave_mod::Patch;
use vave_project::{
    CATALOGUE, DeleteError, Progress, Project, ProjectName, ProjectSlot, SaveError, SaveStart,
    SlotContent, Store,
};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, TrackIndex,
};
use vave_store_check::{Answer, Command, LARGE};

use crate::{REPORTS, emulator_log, mailbox, stop};

static SMALL: ConstStaticCell<Project> = ConstStaticCell::new(Project::new());
static BIG: ConstStaticCell<Project> = ConstStaticCell::new(Project::new());
static LOADED: ConstStaticCell<Project> = ConstStaticCell::new(Project::new());
static SCRATCH: ConstStaticCell<Patch> = ConstStaticCell::new(Patch::new());

struct Projects<H> {
    store: Store<StoreFlash<H>>,
    small: &'static mut Project,
    large: &'static mut Project,
    loaded: &'static mut Project,
    scratch: &'static mut Patch,
}

/// Carries out commands for as long as the image runs.
pub(crate) fn run<H: Hardware>(flash: StoreFlash<H>) -> ! {
    let mut projects = Projects {
        store: Store::scan(flash),
        small: SMALL.take(),
        large: BIG.take(),
        loaded: LOADED.take(),
        scratch: SCRATCH.take(),
    };
    if fill(projects.large).is_none() {
        emulator_log::write_line("vave-store-check: the notes do not fit");
        stop::halt();
    }
    match projects.store.flash().fault() {
        None => mailbox::answer(Answer::Done, 0),
        Some(refusal) => mailbox::answer(Answer::Refused, refusal as u32),
    }
    loop {
        report();
        if let Some(command) = mailbox::command() {
            let (answer, detail) = projects.carry_out(command);
            mailbox::answer(answer, detail);
        }
    }
}

fn report() {
    REPORTS.note(Reporter::MainLoop, fm1::time::cycles());
}

/// Adds so many notes that the project needs two sectors.
fn fill(project: &mut Project) -> Option<()> {
    for number in 0..512_u16 {
        let [clip, step] = [number / 32, number % 32].map(|number| number.to_le_bytes()[0]);
        let clip = ClipId::new(
            TrackIndex::new(clip % 4).ok()?,
            ClipIndex::new(clip / 4).ok()?,
        );
        let pitch = Pitch::Note(NoteNumber::new(60).ok()?);
        let note = Note::new(ClipStep::new(step).ok()?, NoteLength::new(240).ok()?, pitch);
        project.edit_song(&Edit::Note(clip, note)).ok()?;
    }
    Some(())
}

impl<H: Hardware> Projects<H> {
    fn carry_out(&mut self, command: Command) -> (Answer, u32) {
        match command {
            Command::Save {
                slot,
                letter,
                is_large,
            } => self.save(slot, letter, is_large),
            Command::Delete(slot) => self.delete(slot),
            Command::Load(slot) => self.load(slot),
        }
        .unwrap_or((Answer::Failed, 0))
    }

    fn save(&mut self, slot: u8, letter: u8, is_large: bool) -> Option<(Answer, u32)> {
        let slot = ProjectSlot::new(slot).ok()?;
        let project = if is_large {
            &mut *self.large
        } else {
            &mut *self.small
        };
        let name = [letter, if is_large { b'L' } else { b'S' }];
        project.set_name(ProjectName::new(core::str::from_utf8(&name).ok()?).ok()?);
        if let Err(refusal) = self.store.flash_mut().open() {
            return Some((Answer::Refused, refusal as u32));
        }
        let start = self
            .store
            .save(slot, None, project, &CATALOGUE, self.scratch);
        let result = match start {
            Ok(SaveStart::Writing(mut save)) => loop {
                report();
                match save.step() {
                    Ok(Progress::Working) => {}
                    Ok(Progress::Done) => break Ok(()),
                    Err(error) => break Err(error),
                }
            },
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        };
        self.store.flash_mut().close();
        Some(match result {
            Ok(()) => (Answer::Done, 0),
            Err(SaveError::FlashRefused) => self.refusal(),
            Err(_) => (Answer::Failed, 0),
        })
    }

    fn delete(&mut self, slot: u8) -> Option<(Answer, u32)> {
        let slot = ProjectSlot::new(slot).ok()?;
        if let Err(refusal) = self.store.flash_mut().open() {
            return Some((Answer::Refused, refusal as u32));
        }
        let mut result = Ok(());
        if let Some(mut delete) = self.store.delete(slot, None) {
            result = loop {
                report();
                match delete.step() {
                    Ok(Progress::Working) => {}
                    Ok(Progress::Done) => break Ok(()),
                    Err(error) => break Err(error),
                }
            };
        }
        self.store.flash_mut().close();
        Some(match result {
            Ok(()) => (Answer::Done, 0),
            Err(DeleteError::FlashRefused) => self.refusal(),
            Err(_) => (Answer::Failed, 0),
        })
    }

    fn refusal(&self) -> (Answer, u32) {
        let refusal = self.store.flash().last_refusal();
        (Answer::Refused, refusal.map_or(0, |refusal| refusal as u32))
    }

    fn load(&mut self, slot: u8) -> Option<(Answer, u32)> {
        let slot = ProjectSlot::new(slot).ok()?;
        match self.store.slot(slot).content() {
            SlotContent::Empty => return Some((Answer::Empty, 0)),
            SlotContent::Ready(_) => {}
            SlotContent::Damaged(_) => return None,
        }
        self.store
            .load(slot, &CATALOGUE, self.scratch, self.loaded)
            .ok()?;
        let [letter, size] = *self.loaded.name().as_str().as_bytes() else {
            return None;
        };
        let large = if size == b'L' { LARGE << 8 } else { 0 };
        Some((Answer::Done, u32::from(letter) | large))
    }
}
