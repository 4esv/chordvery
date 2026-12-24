use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{anyhow, Result};
use midir::{MidiInput as MidirInput, MidiInputConnection};

/// The keys down after one of them moved, and when it did.
type Change = (Instant, HashSet<u8>);

pub struct MidiInput {
    _connection: Option<MidiInputConnection<()>>,
    held_notes: Arc<Mutex<HashSet<u8>>>,
    changes: Arc<Mutex<Vec<Change>>>,
    port_name: String,
}

impl MidiInput {
    pub fn new() -> Self {
        Self {
            _connection: None,
            held_notes: Arc::new(Mutex::new(HashSet::new())),
            changes: Arc::new(Mutex::new(Vec::new())),
            port_name: String::new(),
        }
    }

    pub fn list_ports() -> Result<Vec<String>> {
        let midi_in = MidirInput::new("chordvery-list")?;
        let ports = midi_in.ports();

        let names: Vec<String> = ports
            .iter()
            .filter_map(|p| midi_in.port_name(p).ok())
            .collect();

        Ok(names)
    }

    pub fn connect(port_index: usize) -> Result<Self> {
        let midi_in = MidirInput::new("chordvery")?;
        let ports = midi_in.ports();

        if port_index >= ports.len() {
            return Err(anyhow!("Port index {} out of range", port_index));
        }

        let port = &ports[port_index];
        let port_name = midi_in.port_name(port)?;

        let held_notes = Arc::new(Mutex::new(HashSet::new()));
        let held_notes_clone = Arc::clone(&held_notes);
        let changes = Arc::new(Mutex::new(Vec::new()));
        let changes_clone = Arc::clone(&changes);

        let connection = midi_in
            .connect(
                port,
                "chordvery-input",
                move |_timestamp, message, _| {
                    if message.len() >= 3 {
                        let status = message[0] & 0xF0;
                        let note = message[1];
                        let velocity = message[2];

                        let mut notes = held_notes_clone.lock().unwrap();

                        let moved = match status {
                            0x90 if velocity > 0 => notes.insert(note),
                            0x80 | 0x90 => notes.remove(&note),
                            _ => false,
                        };
                        if moved {
                            let change = (Instant::now(), notes.clone());
                            changes_clone.lock().unwrap().push(change);
                        }
                    }
                },
                (),
            )
            // midir's connect error is not Sync on ALSA, so `?` cannot convert it
            .map_err(|e| anyhow!("{e}"))?;

        Ok(Self {
            _connection: Some(connection),
            held_notes,
            changes,
            port_name,
        })
    }

    pub fn connect_first() -> Result<Self> {
        let ports = Self::list_ports()?;

        if ports.is_empty() {
            return Err(anyhow!("No MIDI ports available"));
        }

        Self::connect(default_port(&ports))
    }

    pub fn port_name(&self) -> &str {
        &self.port_name
    }

    pub fn held_notes(&self) -> HashSet<u8> {
        self.held_notes.lock().unwrap().clone()
    }

    /// Every change since the last call, oldest first, so a chord that comes and
    /// goes between two screen updates is still seen.
    pub fn take_changes(&self) -> Vec<Change> {
        std::mem::take(&mut self.changes.lock().unwrap())
    }

    pub fn disconnect(&mut self) {
        self._connection = None;
    }
}

impl Default for MidiInput {
    fn default() -> Self {
        Self::new()
    }
}

/// The first port that can be a keyboard. ALSA always lists its "Midi Through"
/// loopback first, and nothing plays into that.
fn default_port(ports: &[String]) -> usize {
    ports
        .iter()
        .position(|name| !name.starts_with("Midi Through"))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_port_skips_the_alsa_loopback() {
        let ports = ["Midi Through:Midi Through Port-0 14:0", "KeyStep:0 20:0"].map(String::from);
        assert_eq!(default_port(&ports), 1);
        assert_eq!(default_port(&ports[..1]), 0);
    }

    #[test]
    fn test_new() {
        let midi = MidiInput::new();
        assert!(midi.held_notes().is_empty());
    }

    #[test]
    fn test_held_notes_empty() {
        let midi = MidiInput::new();
        let notes = midi.held_notes();
        assert!(notes.is_empty());
    }

    #[test]
    fn test_note_tracking_simulation() {
        let held_notes = Arc::new(Mutex::new(HashSet::new()));

        {
            let mut notes = held_notes.lock().unwrap();
            notes.insert(60);
            notes.insert(64);
            notes.insert(67);
        }

        {
            let notes = held_notes.lock().unwrap();
            assert!(notes.contains(&60));
            assert!(notes.contains(&64));
            assert!(notes.contains(&67));
            assert_eq!(notes.len(), 3);
        }

        {
            let mut notes = held_notes.lock().unwrap();
            notes.remove(&64);
        }

        {
            let notes = held_notes.lock().unwrap();
            assert!(notes.contains(&60));
            assert!(!notes.contains(&64));
            assert!(notes.contains(&67));
            assert_eq!(notes.len(), 2);
        }
    }
}
