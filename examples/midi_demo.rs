//! Plays a chord progression into chordvery over a virtual MIDI port, so you
//! can see it work without a keyboard. macOS and Linux only: Windows has no
//! virtual MIDI ports.
//!
//! ```sh
//! cargo run --example midi_demo   # in one terminal
//! cargo run -- --list             # in another, to find "chordvery demo"
//! cargo run -- --port 0
//! ```
//!
//! `docs/demo.gif` is a recording of chordvery listening to this program.

#[cfg(unix)]
fn main() -> anyhow::Result<()> {
    use std::{thread::sleep, time::Duration};

    use midir::os::unix::VirtualOutput;
    use midir::MidiOutput;

    const VELOCITY: u8 = 90;
    // Dm7, G7, Cmaj7, Am: a ii-V-I in C, then its relative minor.
    const CHORDS: [&[u8]; 4] = [
        &[50, 53, 57, 60],
        &[43, 53, 59, 62],
        &[48, 52, 55, 59],
        &[45, 52, 57, 60],
    ];

    let mut port = MidiOutput::new("chordvery demo")?
        .create_virtual("chordvery demo")
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("Playing on the MIDI port \"chordvery demo\". Ctrl-C stops it.");

    sleep(Duration::from_secs(3));
    for chord in CHORDS.iter().cycle() {
        for &note in *chord {
            port.send(&[0x90, note, VELOCITY])?;
        }
        sleep(Duration::from_millis(2600));
        for &note in *chord {
            port.send(&[0x80, note, 0])?;
        }
        sleep(Duration::from_millis(400));
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This demo needs virtual MIDI ports, which Windows does not have.");
}
