//! Lights one keyboard zone at a time, to discover which is which. Writes to the real keyboard.
//!
//! `cargo run -p fansentry-lights --example identify_zones -- --yes`

use fansentry_lights::{LightError, Lights, ZONE_ID_SETS};
use std::thread;
use std::time::Duration;

fn main() -> Result<(), LightError> {
    if std::env::args().nth(1).as_deref() != Some("--yes") {
        println!("This changes the lights of the real keyboard. Only for the Dell G15 5515. Run it again with --yes.");
        return Ok(());
    }
    let mut lights = Lights::connect(Some("Dell G15 5515"))?;
    for id in ZONE_ID_SETS.as_flattened() {
        println!("id 0x{id:02x}: which part of the keyboard is white?");
        match lights.light_id(*id) {
            Ok(()) => thread::sleep(Duration::from_secs(5)),
            // Another set of ids may still work.
            Err(LightError::Refused) => println!("  refused"),
            Err(e) => return Err(e),
        }
    }
    println!("Put the set that lights up first in ZONE_ID_SETS, in src/lib.rs, with the ids from left to right.");
    Ok(())
}
