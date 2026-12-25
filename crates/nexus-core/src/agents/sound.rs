//! Which change of an agent's state is worth a sound, as herdr has it.

use super::AgentState;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentSound {
    /// It is done; of use only to someone who does not look at it.
    Finished,
    /// It waits for an answer.
    NeedsYou,
}

/// The sound of an agent that goes from one state to another; `None` is no
/// agent. One that ends makes no sound: it left, or its connection did.
pub fn sound_of(before: Option<AgentState>, now: Option<AgentState>) -> Option<AgentSound> {
    use AgentState::{Idle, Waiting, Working};
    match (before, now) {
        (Some(Waiting), Some(Waiting)) => None,
        (_, Some(Waiting)) => Some(AgentSound::NeedsYou),
        (Some(Working | Waiting), Some(Idle)) => Some(AgentSound::Finished),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::{Idle, Waiting, Working};

    #[test]
    fn a_question_is_heard_whatever_the_agent_did_before() {
        for before in [None, Some(Idle), Some(Working)] {
            assert_eq!(sound_of(before, Some(Waiting)), Some(AgentSound::NeedsYou), "{before:?}");
        }
        assert_eq!(sound_of(Some(Waiting), Some(Waiting)), None, "once");
    }

    #[test]
    fn an_agent_that_comes_to_rest_has_finished() {
        assert_eq!(sound_of(Some(Working), Some(Idle)), Some(AgentSound::Finished));
        assert_eq!(sound_of(Some(Waiting), Some(Idle)), Some(AgentSound::Finished));
    }

    #[test]
    fn starting_working_and_leaving_are_silent() {
        for (before, now) in [
            (None, Some(Idle)),
            (Some(Idle), Some(Idle)),
            (None, Some(Working)),
            (Some(Idle), Some(Working)),
            (Some(Waiting), Some(Working)),
            (Some(Working), None),
            (Some(Waiting), None),
            (None, None),
        ] {
            assert_eq!(sound_of(before, now), None, "{before:?} -> {now:?}");
        }
    }
}
