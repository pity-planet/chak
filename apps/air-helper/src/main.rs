//! AirDrop needs the Wi-Fi card for itself, since Windows' own driver does not speak what Apple's devices speak between each
//! other. This small program, set up once by an administrator, lends the card to the radio programs and gives it back. The app
//! can only request a card loan, signal fixed events and return the card. Only administrators can write the tools it runs.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod card;
#[cfg(windows)]
mod meter;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod tap;
#[cfg(windows)]
mod wlan;

#[cfg(windows)]
fn main() {
    let what = std::env::args().nth(1).unwrap_or_default();
    let done = match what.as_str() {
        "check" => {
            let card = match card::Card::find() {
                Ok(c) => c,
                Err(e) if e == "unsupported card" => std::process::exit(20),
                Err(_) => std::process::exit(22),
            };
            if std::env::current_exe().ok().and_then(|p| card.check(p.parent()?).ok()).is_none() {
                std::process::exit(21);
            }
            std::process::exit(card.trial_code());
        }
        "setup" => setup::setup(),
        "remove" => setup::remove(),
        "run" => card::run(),
        "back" => card::back(),
        _ => Err("setup, remove, run or back".into()),
    };
    if let Err(e) = done {
        card::note(&format!("failed: {e}"));
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {}
