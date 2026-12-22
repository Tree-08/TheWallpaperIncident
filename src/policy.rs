use std::time::{Duration, Instant};

/// Avoid rebuilding the decoder on every quick Alt+Tab.
const RELEASE_AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Target {
    Playing,
    Paused,
    Unloaded,
}

#[derive(Default)]
pub struct Policy {
    pub manual: bool,
    pub covered: bool,
    pub display_off: bool,
    pub locked: bool,
    pub on_battery: bool,
    pub pause_on_battery: bool,
    pub keep_playing: bool,
    paused_since: Option<Instant>,
}

impl Policy {
    pub fn reason(&self) -> Option<&'static str> {
        if self.manual {
            Some("Paused")
        } else if self.locked {
            Some("Session locked")
        } else if self.display_off {
            Some("Display off")
        } else if self.on_battery && self.pause_on_battery {
            Some("On battery")
        } else if self.covered && !self.keep_playing {
            Some("Desktop covered")
        } else {
            None
        }
    }

    pub fn target(&mut self, now: Instant) -> Target {
        if self.reason().is_none() {
            self.paused_since = None;
            Target::Playing
        } else if now.duration_since(*self.paused_since.get_or_insert(now)) >= RELEASE_AFTER {
            Target::Unloaded
        } else {
            Target::Paused
        }
    }
}

/// Normalized source coordinates for a centered, aspect-preserving fill.
pub fn crop(video: (u32, u32), screen: (i32, i32)) -> Option<[f32; 4]> {
    let (vw, vh) = video;
    let (sw, sh) = screen;
    if vw == 0 || vh == 0 || sw <= 0 || sh <= 0 {
        return None;
    }
    let ratio = (sw as f64 * vh as f64) / (sh as f64 * vw as f64);
    let x = ((1.0 - ratio.min(1.0)) * 0.5) as f32;
    let y = ((1.0 - ratio.recip().min(1.0)) * 0.5) as f32;
    Some([x, y, 1.0 - x, 1.0 - y])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervening_reasons_keep_original_deadline() {
        let now = Instant::now();
        let mut p = Policy {
            covered: true,
            ..Default::default()
        };
        assert_eq!(p.target(now), Target::Paused);
        p.locked = true;
        p.covered = false;
        assert_eq!(p.target(now + RELEASE_AFTER), Target::Unloaded);
        p.manual = true;
        p.locked = false;
        assert_eq!(p.target(now + RELEASE_AFTER), Target::Unloaded);
        p.manual = false;
        assert_eq!(p.target(now + RELEASE_AFTER), Target::Playing);
    }

    #[test]
    fn quick_switches_reset_the_deadline() {
        let mut p = Policy {
            manual: true,
            ..Default::default()
        };
        let now = Instant::now();
        assert_eq!(p.target(now), Target::Paused);
        p.manual = false;
        assert_eq!(p.target(now + Duration::from_secs(5)), Target::Playing);
        p.display_off = true;
        assert_eq!(p.target(now + Duration::from_secs(6)), Target::Paused);
    }

    #[test]
    fn battery_and_cover_options_are_independent() {
        let mut p = Policy {
            on_battery: true,
            covered: true,
            keep_playing: true,
            ..Default::default()
        };
        assert_eq!(p.reason(), None);
        p.pause_on_battery = true;
        assert_eq!(p.reason(), Some("On battery"));
        p.on_battery = false;
        p.keep_playing = false;
        assert_eq!(p.reason(), Some("Desktop covered"));
    }

    #[test]
    fn manual_pause_survives_uncover_and_unlock() {
        let mut p = Policy {
            covered: true,
            manual: true,
            locked: true,
            ..Default::default()
        };
        let now = Instant::now();
        assert_eq!(p.target(now), Target::Paused);
        p.locked = false;
        p.covered = false;
        assert_eq!(p.target(now + RELEASE_AFTER), Target::Unloaded);
        assert_eq!(p.reason(), Some("Paused"));
    }

    #[test]
    fn display_off_overrides_keep_playing() {
        let mut p = Policy {
            keep_playing: true,
            display_off: true,
            ..Default::default()
        };
        let now = Instant::now();
        assert_eq!(p.target(now), Target::Paused);
        p.display_off = false;
        assert_eq!(p.target(now), Target::Playing);
    }

    #[test]
    fn centered_crop_for_wide_tall_and_matching_aspects() {
        assert_eq!(crop((1920, 1080), (1280, 720)), Some([0., 0., 1., 1.]));
        assert_eq!(crop((200, 100), (100, 100)), Some([0.25, 0., 0.75, 1.]));
        assert_eq!(crop((100, 200), (100, 100)), Some([0., 0.25, 1., 0.75]));
        assert_eq!(crop((0, 1), (500, 500)), None);
        assert_eq!(crop((99, 99), (500, 0)), None);
    }
}
