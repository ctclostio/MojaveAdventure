use crossterm::event::{self, KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use std::cell::Cell;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Event {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Tick,
    Resize,
}

pub struct EventHandler {
    tick_rate: Duration,
    last_tick: Cell<Instant>,
    /// Whether an event was returned since the last tick
    event_since_tick: Cell<bool>,
}

impl EventHandler {
    pub fn new(tick_rate_ms: u64) -> Self {
        Self {
            tick_rate: Duration::from_millis(tick_rate_ms),
            last_tick: Cell::new(Instant::now()),
            event_since_tick: Cell::new(false),
        }
    }

    /// Poll for the next event, or return a tick once the tick rate has passed
    ///
    /// Ticks also come during a steady flow of events (mouse movement, a held key), since
    /// streaming and autosave run on them. At least one event is let through between two
    /// ticks, so input still works when drawing takes longer than the tick rate.
    pub fn next(&self) -> std::io::Result<Event> {
        let remaining = self
            .tick_rate
            .saturating_sub(self.last_tick.get().elapsed());
        if remaining.is_zero() && self.event_since_tick.get() {
            return Ok(self.tick());
        }

        if event::poll(remaining)? {
            self.event_since_tick.set(true);
            match event::read()? {
                event::Event::Key(key) => {
                    // Only process key press events to avoid double-triggering
                    if key.kind == event::KeyEventKind::Press {
                        Ok(Event::Key(key))
                    } else {
                        Ok(Event::Tick)
                    }
                }
                event::Event::Mouse(mouse) => Ok(Event::Mouse(mouse)),
                event::Event::Resize(_, _) => Ok(Event::Resize),
                _ => Ok(Event::Tick),
            }
        } else {
            Ok(self.tick())
        }
    }

    fn tick(&self) -> Event {
        self.last_tick.set(Instant::now());
        self.event_since_tick.set(false);
        Event::Tick
    }
}

/// Check if the key event is Ctrl+C (quit)
#[allow(dead_code)]
pub fn is_quit_key(key: KeyEvent) -> bool {
    matches!(
        key,
        KeyEvent {
            code: KeyCode::Char('c'),
            modifiers: KeyModifiers::CONTROL,
            ..
        }
    )
}

/// Check if the key event is Enter
#[allow(dead_code)]
pub fn is_enter_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Enter)
}

/// Check if the key event is Backspace
#[allow(dead_code)]
pub fn is_backspace_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Backspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tick_is_not_starved_by_events() {
        let handler = EventHandler::new(5);
        // As after a mouse event that arrived within the tick rate
        handler.event_since_tick.set(true);
        std::thread::sleep(Duration::from_millis(10));

        // The tick is due, so it comes before any waiting event is read
        assert!(matches!(handler.next().unwrap(), Event::Tick));

        // The next call lets an event through first
        assert!(!handler.event_since_tick.get());
    }
}
