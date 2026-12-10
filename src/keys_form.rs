//! The "keys" screen: paste API keys once, they are saved to the system
//! keyring and tested straight away.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::data::Request;
use crate::secrets::{self, KeyName, Origin};

#[derive(Debug, Clone, PartialEq)]
pub enum FieldStatus {
    Missing,
    /// Stored already; the masked value is shown.
    Stored(Origin, String),
    Checking,
    Works,
    Rejected(String),
    /// The keyring itself could not be read or written.
    KeyringError(String),
}

pub enum FormAction {
    Stay,
    Close,
}

pub struct KeysForm {
    /// Which field the cursor is in (index into `KeyName::ALL`).
    pub field: usize,
    /// What has been typed or pasted in this session, not yet saved.
    pub input: [String; 3],
    pub status: [FieldStatus; 3],
}

impl KeysForm {
    /// Reads what is stored already, so the form shows it.
    pub fn load() -> Self {
        let status = KeyName::ALL.map(|k| match secrets::load(k) {
            Ok(Some((v, origin))) => FieldStatus::Stored(origin, secrets::mask(&v)),
            Ok(None) => FieldStatus::Missing,
            Err(e) => FieldStatus::KeyringError(e),
        });
        Self { field: first_missing(&status), input: Default::default(), status }
    }

    pub fn all_missing(&self) -> bool {
        self.status.iter().all(|s| matches!(s, FieldStatus::Missing))
    }

    /// Handles a key. Returns requests to run (key checks) and whether to close.
    pub fn on_key(&mut self, key: KeyEvent) -> (FormAction, Vec<Request>) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return (FormAction::Close, Vec::new()),
            KeyCode::Tab | KeyCode::Down => self.field = (self.field + 1) % 3,
            KeyCode::BackTab | KeyCode::Up => self.field = (self.field + 2) % 3,
            KeyCode::Enter => return (FormAction::Stay, self.submit()),
            KeyCode::Backspace => {
                self.input[self.field].pop();
            }
            KeyCode::Char('u') if ctrl => self.input[self.field].clear(),
            KeyCode::Char(c) if !ctrl && !c.is_whitespace() => self.input[self.field].push(c),
            _ => {}
        }
        (FormAction::Stay, Vec::new())
    }

    /// Pasted text goes into the current field, minus stray spaces and newlines.
    pub fn on_paste(&mut self, text: &str) {
        self.input[self.field].extend(text.chars().filter(|c| !c.is_whitespace()));
    }

    /// Saves whatever was typed, then asks for every complete key set to be tested.
    fn submit(&mut self) -> Vec<Request> {
        for (i, k) in KeyName::ALL.into_iter().enumerate() {
            let typed = std::mem::take(&mut self.input[i]);
            if typed.is_empty() {
                continue;
            }
            self.status[i] = match secrets::save(k, &typed) {
                Ok(()) => FieldStatus::Stored(Origin::Keyring, secrets::mask(&typed)),
                Err(e) => FieldStatus::KeyringError(e),
            };
        }

        let value = |k| secrets::load(k).ok().flatten().map(|(v, _)| v);
        let mut requests = Vec::new();
        if let (Some(key_id), Some(secret)) = (value(KeyName::AlpacaId), value(KeyName::AlpacaSecret)) {
            self.status[0] = FieldStatus::Checking;
            self.status[1] = FieldStatus::Checking;
            requests.push(Request::CheckAlpaca { key_id, secret });
        }
        if let Some(key) = value(KeyName::Finnhub) {
            self.status[2] = FieldStatus::Checking;
            requests.push(Request::CheckFinnhub { key });
        }
        self.field = first_missing(&self.status);
        requests
    }

    pub fn on_check(&mut self, key: KeyName, result: Result<(), String>) {
        let status = match result {
            Ok(()) => FieldStatus::Works,
            Err(e) => FieldStatus::Rejected(e),
        };
        match key {
            KeyName::AlpacaId | KeyName::AlpacaSecret => {
                self.status[0] = status.clone();
                self.status[1] = status;
            }
            KeyName::Finnhub => self.status[2] = status,
            KeyName::Tavily => {}
        }
    }
}

fn first_missing(status: &[FieldStatus; 3]) -> usize {
    status.iter().position(|s| matches!(s, FieldStatus::Missing)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    fn form() -> KeysForm {
        KeysForm {
            field: 0,
            input: Default::default(),
            status: [FieldStatus::Missing, FieldStatus::Missing, FieldStatus::Missing],
        }
    }

    #[test]
    fn typing_and_paste_fill_the_current_field() {
        let mut f = form();
        f.on_key(KeyEvent::from(KeyCode::Char('P')));
        f.on_paste(" KABC\n");
        assert_eq!(f.input[0], "PKABC");
        f.on_key(KeyEvent::from(KeyCode::Tab));
        f.on_paste("secret");
        assert_eq!((f.field, f.input[1].as_str()), (1, "secret"));
        f.on_key(KeyEvent::from(KeyCode::Up));
        f.on_key(KeyEvent::from(KeyCode::Backspace));
        assert_eq!(f.input[0], "PKAB");
    }

    #[test]
    fn alpaca_result_marks_both_fields() {
        let mut f = form();
        f.on_check(KeyName::AlpacaId, Err("rejected".into()));
        assert_eq!(f.status[1], FieldStatus::Rejected("rejected".into()));
        f.on_check(KeyName::Finnhub, Ok(()));
        assert_eq!(f.status[2], FieldStatus::Works);
    }
}
