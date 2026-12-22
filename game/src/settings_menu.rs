use psx_mc::{Block, Card};
use psx_settings::{CardError, Profile};

/// A second press confirms formatting a blank card. A directory that has
/// appeared since the prompt means the player needs to start a fresh save.
/// Both settings and staged world saves discard the prompt on this error.
#[inline]
#[optimize(size)]
pub fn prepare_card<B: Block>(card: &mut Card<B>, format_ok: bool) -> psx_mc::Result<()> {
    match (card.is_formatted()?, format_ok) {
        (true, false) => Ok(()),
        (false, false) => Err(psx_mc::Error::NotFormatted),
        (false, true) => card.format(),
        (true, true) => Err(psx_mc::Error::Exists),
    }
}

/// What one press of SAVE SETTINGS did to the card.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CardSave {
    Saved,
    /// The card has no directory and was left untouched. Pressing SAVE
    /// SETTINGS again, which is the player's answer to the prompt, formats it.
    BlankCard,
    CardChanged,
    Full,
    Failed,
}

/// Write a profile file with the game's grass-block card icon.
#[inline(never)]
#[optimize(size)]
fn write_profile<B: Block, const ACTIONS: usize, const SCORES: usize>(
    card: &mut Card<B>,
    name: &str,
    title: &str,
    profile: &Profile<ACTIONS, SCORES>,
) -> Result<(), CardError> {
    if !card.is_formatted().map_err(CardError::Card)? {
        return Err(CardError::Card(psx_mc::Error::NotFormatted));
    }
    let mut bytes = [0u8; psx_settings::MAX_RECORD_LEN];
    let len = profile.encode(&mut bytes).map_err(CardError::Codec)?;
    let icon = crate::card_icon::grass_block();
    card.write_with_icon(name, title, &bytes[..len], &icon)
        .map_err(CardError::Card)
}

/// Keep the rare confirmation path separate so both paths share the profile
/// writer and card probe in the size-optimized guest.
#[inline(never)]
#[optimize(size)]
fn save_confirmed<B: Block, const ACTIONS: usize, const SCORES: usize>(
    card: &mut Card<B>,
    name: &str,
    title: &str,
    profile: &Profile<ACTIONS, SCORES>,
) -> Result<(), CardError> {
    prepare_card(card, true).map_err(CardError::Card)?;
    write_profile(card, name, title, profile)
}

/// Write the profile to the card. A blank card is refused and left alone
/// until `format_ok`, so the first press asks and the second formats, the
/// same two-step the world's SAVE TO CARD uses.
#[optimize(size)]
pub fn save_to_card<B: Block, const ACTIONS: usize, const SCORES: usize>(
    card: &mut Card<B>,
    name: &str,
    title: &str,
    profile: &Profile<ACTIONS, SCORES>,
    format_ok: bool,
) -> CardSave {
    // The ordinary settings save already probes for a blank card.
    let result = if format_ok {
        save_confirmed(card, name, title, profile)
    } else {
        write_profile(card, name, title, profile)
    };
    match result {
        Ok(()) => CardSave::Saved,
        Err(CardError::Card(psx_mc::Error::NotFormatted)) => CardSave::BlankCard,
        Err(CardError::Card(psx_mc::Error::Exists)) if format_ok => CardSave::CardChanged,
        Err(CardError::Card(psx_mc::Error::NoSpace)) => CardSave::Full,
        Err(_) => CardSave::Failed,
    }
}
