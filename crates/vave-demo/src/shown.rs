use vave_engine::SHOWN_PARAMETERS;
use vave_mod::{ParameterIndex, Patch, Place};

const FIRST: ParameterIndex = match ParameterIndex::new(0) {
    Ok(index) => index,
    Err(_) => panic!("a patch has a first parameter"),
};

/// The parameters of a track whose values the screen shows, as the engine names them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShownParameters {
    parameters: [ParameterIndex; SHOWN_PARAMETERS],
    count: usize,
    /// Whether the patch has the parameter at each place of the list of the screen.
    is_known: [bool; SHOWN_PARAMETERS],
}

impl ShownParameters {
    pub(crate) const NONE: Self = Self {
        parameters: [FIRST; SHOWN_PARAMETERS],
        count: 0,
        is_known: [false; SHOWN_PARAMETERS],
    };

    /// Finds the parameters with these places and numbers in a patch.
    pub(crate) fn of(patch: &Patch, wanted: impl Iterator<Item = (Place, u8)>) -> Self {
        let mut shown = Self::NONE;
        for (is_known, (place, number)) in shown.is_known.iter_mut().zip(wanted) {
            if let Some(parameter) = patch.parameter(place, number)
                && let Some(entry) = shown.parameters.get_mut(shown.count)
            {
                *entry = parameter;
                shown.count += 1;
                *is_known = true;
            }
        }
        shown
    }

    pub(crate) fn list(&self) -> &[ParameterIndex] {
        self.parameters.get(..self.count).unwrap_or_default()
    }

    /// Returns the reported values at the places of the list of the screen.
    pub(crate) fn values(&self, reported: &[f32]) -> impl Iterator<Item = Option<f32>> {
        let mut reported = reported.iter().copied();
        self.is_known
            .iter()
            .map(move |is_known| if *is_known { reported.next() } else { None })
    }
}
