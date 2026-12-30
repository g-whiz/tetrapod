use vave_hal::{
    Refusal, StoreFlash,
    simulated::{Command, find_misuse},
};
use vave_mod::Patch;
use vave_project::{
    CATALOGUE, DeleteError, Progress, Project, ProjectSlot, SaveError, SaveStart, SlotContent,
    Store,
};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, TrackIndex,
};

use crate::device::{FACTS, SimulatedDevice};

/// Returns a project with a label of up to 4 characters and as many notes, of which 512 need two sectors.
pub(crate) fn project(name: &str, notes: u16) -> Project {
    let mut project = Project::new();
    let mut seed = [0; 4];
    seed[..name.len()].copy_from_slice(name.as_bytes());
    let seed = u32::from_le_bytes(seed);
    project.edit_song(&Edit::Seed(seed)).unwrap();
    for number in 0..notes {
        let [clip, step] = [number / 32, number % 32].map(|number| u8::try_from(number).unwrap());
        let track = TrackIndex::new(clip % 4).unwrap();
        let clip = ClipId::new(track, ClipIndex::new(clip / 4).unwrap());
        let step = ClipStep::new(step).unwrap();
        let pitch = Pitch::Note(NoteNumber::new(60).unwrap());
        let note = Note::new(step, NoteLength::new(240).unwrap(), pitch);
        project.edit_song(&Edit::Note(clip, note)).unwrap();
    }
    project
}

pub(crate) fn slot(number: u8) -> ProjectSlot {
    ProjectSlot::new(number).unwrap()
}

/// A device that runs a store.
#[derive(Debug)]
pub(crate) struct Unit(Option<Store<StoreFlash<SimulatedDevice>>>);

impl Unit {
    pub(crate) fn start(device: SimulatedDevice) -> Self {
        let reports = device.reports();
        Self(Some(Store::scan(StoreFlash::new(device, FACTS, reports))))
    }

    pub(crate) fn new() -> Self {
        Self::start(SimulatedDevice::new())
    }

    pub(crate) fn store(&mut self) -> &mut Store<StoreFlash<SimulatedDevice>> {
        self.0.as_mut().unwrap()
    }

    pub(crate) fn flash(&mut self) -> &mut StoreFlash<SimulatedDevice> {
        self.store().flash_mut()
    }

    pub(crate) fn device(&mut self) -> &mut SimulatedDevice {
        self.flash().hardware_mut()
    }

    /// Restarts with what `start` makes of the device.
    pub(crate) fn restart(&mut self, start: impl FnOnce(SimulatedDevice) -> SimulatedDevice) {
        let flash = self.0.take().unwrap().into_flash();
        *self = Self::start(start(flash.into_hardware()));
    }

    /// Opens the flash, makes all steps of a save, and closes the flash.
    pub(crate) fn save(&mut self, number: u8, project: &Project) -> Result<(), SaveError> {
        self.flash()
            .open()
            .map_err(|_refusal| SaveError::FlashRefused)?;
        let mut scratch = Patch::new();
        let save = self
            .store()
            .save(slot(number), None, project, &CATALOGUE, &mut scratch)?;
        let mut result = Ok(Progress::Done);
        if let SaveStart::Writing(mut save) = save {
            result = loop {
                match save.step() {
                    Ok(Progress::Working) => {}
                    end => break end,
                }
            };
        }
        if !self.device().has_reset {
            self.flash().close();
        }
        result.map(|_| ())
    }

    pub(crate) fn delete(&mut self, number: u8) -> Result<(), DeleteError> {
        self.flash()
            .open()
            .map_err(|_refusal| DeleteError::FlashRefused)?;
        let mut result = Ok(Progress::Done);
        if let Some(mut delete) = self.store().delete(slot(number), None) {
            result = loop {
                match delete.step() {
                    Ok(Progress::Working) => {}
                    end => break end,
                }
            };
        }
        if !self.device().has_reset {
            self.flash().close();
        }
        result.map(|_| ())
    }

    /// Returns the label of the project in a slot, after a load with every check.
    pub(crate) fn load(&mut self, number: u8) -> Option<String> {
        if self.store().slot(slot(number)).content() == SlotContent::Empty {
            return None;
        }
        let mut project = Project::new();
        let store = self.store();
        store
            .load(slot(number), &CATALOGUE, &mut Patch::new(), &mut project)
            .unwrap();
        let bytes = project.song().seed().to_le_bytes();
        let label = bytes.into_iter().take_while(|byte| *byte != 0);
        Some(label.map(char::from).collect())
    }

    pub(crate) fn last_refusal(&mut self) -> Option<Refusal> {
        self.flash().last_refusal()
    }

    /// Returns the commands since the last call, after a check of their order.
    pub(crate) fn take_log(&mut self) -> Vec<Command> {
        let log = core::mem::take(&mut self.device().log);
        assert_eq!(find_misuse(&log, false), None);
        log
    }
}

pub(crate) fn can_change(command: &Command) -> bool {
    matches!(command.code, 0x01 | 0x02 | 0x06 | 0x11 | 0x20 | 0x31 | 0x50)
}
